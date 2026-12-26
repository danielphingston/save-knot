package api

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func TestOperationsOutliveTheirRequestButNotTheServer(t *testing.T) {
	t.Parallel()
	var running operations
	ctx, leave := context.WithCancel(context.Background())
	request := httptest.NewRequestWithContext(ctx, http.MethodPost, "/api/sync", nil)
	response := &streamResponse{ResponseRecorder: httptest.NewRecorder()}
	work, done, ok := running.begin(request.Context(), response)
	if !ok || !response.changed || !response.deadline.IsZero() {
		t.Fatal("the operation kept a finite response deadline")
	}
	leave()
	if work.Err() != nil {
		t.Fatal("closing the tab canceled the operation")
	}

	stopped := make(chan error, 1)
	go func() { stopped <- running.close() }()
	select {
	case <-work.Done():
	case <-time.After(2 * time.Second):
		t.Fatal("shutdown did not cancel the operation")
	}
	if !errors.Is(work.Err(), context.Canceled) {
		t.Fatalf("unexpected cancellation: %v", work.Err())
	}
	select {
	case <-stopped:
		t.Fatal("shutdown did not wait for the operation to unwind")
	case <-time.After(20 * time.Millisecond):
	}
	done()
	if err := <-stopped; err != nil {
		t.Fatal(err)
	}

	late := httptest.NewRecorder()
	if _, _, ok := running.begin(context.Background(), late); ok || late.Code != http.StatusServiceUnavailable {
		t.Fatalf("an operation started during shutdown: %d", late.Code)
	}
}
