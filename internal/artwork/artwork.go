// Package artwork downloads store cover art once and keeps it on disk, so the
// UI never makes its own requests to a store's servers.
package artwork

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

const (
	maxCoverSize      = 5 << 20
	parallelDownloads = 2
	missingRetry      = 24 * time.Hour
	failureRetry      = 10 * time.Minute
)

// ErrNoCover means that a game has no downloadable cover, or that a recent
// attempt failed and it is too early to ask the store again.
var ErrNoCover = errors.New("cover art is not available")

type Cache struct {
	directory string
	client    *http.Client
	allowed   func(*url.URL) bool
	now       func() time.Time
	slots     chan struct{}

	mu       sync.Mutex
	inFlight map[string]*download
	retryAt  map[string]time.Time
}

type download struct {
	done chan struct{}
	err  error
}

func New(directory string) *Cache {
	cache := &Cache{
		directory: directory, allowed: steamHost, now: time.Now,
		slots:    make(chan struct{}, parallelDownloads),
		inFlight: make(map[string]*download), retryAt: make(map[string]time.Time),
	}
	cache.client = &http.Client{
		Timeout: 20 * time.Second,
		CheckRedirect: func(request *http.Request, via []*http.Request) error {
			if len(via) > 3 || !cache.allowed(request.URL) {
				return errors.New("cover redirect is not allowed")
			}
			return nil
		},
	}
	return cache
}

// steamHost limits downloads to Steam's image servers. Image addresses can
// arrive in metadata from another device, so they are not trusted.
func steamHost(address *url.URL) bool {
	return address.Scheme == "https" && address.Port() == "" && strings.HasSuffix(address.Hostname(), ".steamstatic.com")
}

// Cover returns the local file for a cover address, downloading it if needed.
// Simultaneous calls for one address share a download.
func (c *Cache) Cover(ctx context.Context, address string) (string, error) {
	parsed, err := url.Parse(address)
	if err != nil || !c.allowed(parsed) {
		return "", ErrNoCover
	}
	digest := sha256.Sum256([]byte(address))
	key := hex.EncodeToString(digest[:16])
	destination := filepath.Join(c.directory, key)
	if _, err := os.Stat(destination); err == nil {
		return destination, nil
	} else if !errors.Is(err, os.ErrNotExist) {
		return "", fmt.Errorf("inspect cached cover: %w", err)
	}
	pending, owner, err := c.join(key)
	if err != nil {
		return "", err
	}
	if owner {
		// The result is shared, so it must not depend on the first caller
		// staying connected. The client timeout still bounds it.
		go c.run(context.WithoutCancel(ctx), key, address, destination, pending)
	}
	select {
	case <-pending.done:
		return destination, pending.err
	case <-ctx.Done():
		return "", ctx.Err()
	}
}

func (c *Cache) join(key string) (*download, bool, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if pending, ok := c.inFlight[key]; ok {
		return pending, false, nil
	}
	if retry, ok := c.retryAt[key]; ok && c.now().Before(retry) {
		return nil, false, ErrNoCover
	}
	pending := &download{done: make(chan struct{})}
	c.inFlight[key] = pending
	return pending, true, nil
}

func (c *Cache) run(ctx context.Context, key, address, destination string, pending *download) {
	c.slots <- struct{}{}
	retry, err := c.fetch(ctx, address, destination)
	<-c.slots
	if err != nil {
		slog.Debug("download cover art", "error", err)
		pending.err = fmt.Errorf("%w: %w", ErrNoCover, err)
	}
	c.mu.Lock()
	delete(c.inFlight, key)
	if err != nil {
		c.retryAt[key] = c.now().Add(retry)
	} else {
		delete(c.retryAt, key)
	}
	c.mu.Unlock()
	close(pending.done)
}

func (c *Cache) fetch(ctx context.Context, address, destination string) (time.Duration, error) {
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, address, nil)
	if err != nil {
		return failureRetry, err
	}
	response, err := c.client.Do(request)
	if err != nil {
		return failureRetry, err
	}
	data, readErr := io.ReadAll(io.LimitReader(response.Body, maxCoverSize+1))
	if err := errors.Join(readErr, response.Body.Close()); err != nil {
		return failureRetry, err
	}
	if response.StatusCode == http.StatusNotFound || response.StatusCode == http.StatusGone {
		return missingRetry, fmt.Errorf("unexpected HTTP status %s", response.Status)
	}
	if response.StatusCode != http.StatusOK {
		return failureRetry, fmt.Errorf("unexpected HTTP status %s", response.Status)
	}
	if len(data) > maxCoverSize {
		return missingRetry, fmt.Errorf("cover exceeds %d bytes", maxCoverSize)
	}
	switch contentType := http.DetectContentType(data); contentType {
	case "image/jpeg", "image/png", "image/webp":
	default:
		return missingRetry, fmt.Errorf("unsupported cover type %q", contentType)
	}
	return failureRetry, store(destination, data)
}

func store(destination string, data []byte) error {
	if err := os.MkdirAll(filepath.Dir(destination), 0o700); err != nil {
		return fmt.Errorf("create cover directory: %w", err)
	}
	temporary, err := os.CreateTemp(filepath.Dir(destination), "cover-*")
	if err != nil {
		return fmt.Errorf("create cover file: %w", err)
	}
	_, writeErr := temporary.Write(data)
	err = errors.Join(writeErr, temporary.Close())
	if err == nil {
		err = os.Rename(temporary.Name(), destination)
	}
	if err != nil {
		return errors.Join(fmt.Errorf("store cover: %w", err), os.Remove(temporary.Name()))
	}
	return nil
}
