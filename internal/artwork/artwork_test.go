package artwork

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

var picture = []byte("\x89PNG\r\n\x1a\n picture")

func newTestCache(t *testing.T, handler http.HandlerFunc) (*Cache, string) {
	t.Helper()
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	cache := New(t.TempDir())
	cache.allowed = func(address *url.URL) bool { return "http://"+address.Host == server.URL }
	return cache, server.URL
}

func TestCoverIsDownloadedOnce(t *testing.T) {
	t.Parallel()
	var requests atomic.Int32
	cache, server := newTestCache(t, func(writer http.ResponseWriter, _ *http.Request) {
		requests.Add(1)
		time.Sleep(20 * time.Millisecond)
		if _, err := writer.Write(picture); err != nil {
			t.Error(err)
		}
	})
	var waiting sync.WaitGroup
	for range 12 {
		waiting.Go(func() {
			path, err := cache.Cover(context.Background(), server+"/header.jpg")
			if err != nil {
				t.Error(err)
				return
			}
			if data, err := os.ReadFile(path); err != nil || string(data) != string(picture) {
				t.Errorf("unexpected cover: %q %v", data, err)
			}
		})
	}
	waiting.Wait()
	restarted := New(cache.directory)
	restarted.allowed = cache.allowed
	if _, err := restarted.Cover(context.Background(), server+"/header.jpg"); err != nil {
		t.Fatal(err)
	}
	if requests.Load() != 1 {
		t.Fatalf("the cover was requested %d times", requests.Load())
	}
}

func TestMissingCoverIsNotRequestedAgainForADay(t *testing.T) {
	t.Parallel()
	var requests atomic.Int32
	cache, server := newTestCache(t, func(writer http.ResponseWriter, request *http.Request) {
		requests.Add(1)
		http.NotFound(writer, request)
	})
	now := time.Now()
	cache.now = func() time.Time { return now }
	look := func() {
		t.Helper()
		if _, err := cache.Cover(context.Background(), server+"/missing.jpg"); !errors.Is(err, ErrNoCover) {
			t.Fatalf("missing cover returned %v", err)
		}
	}
	look()
	look()
	now = now.Add(23 * time.Hour)
	look()
	if requests.Load() != 1 {
		t.Fatalf("a missing cover was requested %d times in a day", requests.Load())
	}
	now = now.Add(2 * time.Hour)
	look()
	if requests.Load() != 2 {
		t.Fatal("a missing cover was never tried again")
	}
}

func TestOnlySteamImagesAreDownloaded(t *testing.T) {
	t.Parallel()
	for address, want := range map[string]bool{
		"https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1/header.jpg": true,
		"http://shared.akamai.steamstatic.com/header.jpg":                                 false,
		"https://steamstatic.com.example.org/header.jpg":                                  false,
		"https://evilsteamstatic.com/header.jpg":                                          false,
		"https://cdn.steamstatic.com:8443/header.jpg":                                     false,
		"https://127.0.0.1/header.jpg":                                                    false,
		"file:///etc/passwd":                                                              false,
	} {
		parsed, err := url.Parse(address)
		if err != nil {
			t.Fatal(err)
		}
		if steamHost(parsed) != want {
			t.Errorf("%s allowed = %v", address, !want)
		}
	}
}

func TestNonPicturesAreNotStored(t *testing.T) {
	t.Parallel()
	cache, server := newTestCache(t, func(writer http.ResponseWriter, _ *http.Request) {
		if _, err := writer.Write([]byte("<html>not a picture</html>")); err != nil {
			t.Error(err)
		}
	})
	if _, err := cache.Cover(context.Background(), server+"/header.jpg"); !errors.Is(err, ErrNoCover) {
		t.Fatalf("a web page was accepted as a cover: %v", err)
	}
	if entries, err := os.ReadDir(cache.directory); err != nil || len(entries) != 0 {
		t.Fatalf("a rejected download left files behind: %v %v", entries, err)
	}
}
