package app

import (
	"sync"
	"time"
)

const (
	backoffBase  = 5 * time.Minute
	backoffLimit = 2 * time.Hour
)

// backoff spaces out automatic R2 uploads after failures that would repeat,
// such as a revoked token or no network. Manual actions ignore it.
type backoff struct {
	mu       sync.Mutex
	failures int
	failedAt time.Time
}

func (b *backoff) failed(now time.Time) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.failures++
	b.failedAt = now
}

func (b *backoff) succeeded() {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.failures = 0
}

// active reports whether automatic uploads should still wait. A connection
// verified after the last failure, for example by saving new credentials, ends
// the wait early.
func (b *backoff) active(now time.Time, verifiedAt *time.Time) bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.failures == 0 || verifiedAt != nil && verifiedAt.After(b.failedAt) {
		return false
	}
	delay := backoffLimit
	if doublings := b.failures - 1; doublings < 5 {
		delay = min(backoffBase<<doublings, backoffLimit)
	}
	return now.Before(b.failedAt.Add(delay))
}
