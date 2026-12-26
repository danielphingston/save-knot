package api

import (
	"context"
	"errors"
	"log/slog"
	"net/http"
	"sync"
	"time"
)

// operationDrain bounds how long shutdown waits for canceled work to unwind.
const operationDrain = 5 * time.Second

// operations runs the requests that change saves, backups, or R2. They finish
// even when the browser tab that started them closes, and they may take longer
// than the normal response timeout. Shutdown still cancels them.
type operations struct {
	mu      sync.Mutex
	closed  bool
	next    int
	cancels map[int]context.CancelFunc
	active  sync.WaitGroup
}

func (o *operations) begin(parent context.Context, writer http.ResponseWriter) (context.Context, func(), bool) {
	if !clearWriteDeadline(writer) {
		return nil, nil, false
	}
	o.mu.Lock()
	defer o.mu.Unlock()
	if o.closed {
		writeError(writer, http.StatusServiceUnavailable, errors.New("SaveKnot is shutting down"))
		return nil, nil, false
	}
	ctx, cancel := context.WithCancel(context.WithoutCancel(parent))
	if o.cancels == nil {
		o.cancels = make(map[int]context.CancelFunc)
	}
	id := o.next
	o.next++
	o.cancels[id] = cancel
	o.active.Add(1)
	return ctx, func() {
		cancel()
		o.mu.Lock()
		delete(o.cancels, id)
		o.mu.Unlock()
		o.active.Done()
	}, true
}

func (o *operations) close() error {
	o.mu.Lock()
	o.closed = true
	for _, cancel := range o.cancels {
		cancel()
	}
	o.mu.Unlock()
	finished := make(chan struct{})
	go func() {
		o.active.Wait()
		close(finished)
	}()
	timer := time.NewTimer(operationDrain)
	defer timer.Stop()
	select {
	case <-finished:
		return nil
	case <-timer.C:
		return errors.New("background operations did not stop in time")
	}
}

func clearWriteDeadline(writer http.ResponseWriter) bool {
	if err := http.NewResponseController(writer).SetWriteDeadline(time.Time{}); err != nil && !errors.Is(err, http.ErrNotSupported) {
		slog.Warn("clear response deadline", "error", err)
		return false
	}
	return true
}
