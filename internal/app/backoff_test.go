package app

import (
	"errors"
	"fmt"
	"testing"
	"time"

	"github.com/saveknot/saveknot/internal/core"
	"github.com/saveknot/saveknot/internal/remote"
)

func TestBackoffDoublesUpToItsLimitAndEndsOnVerification(t *testing.T) {
	t.Parallel()
	start := time.Unix(1_700_000_000, 0)
	var wait backoff
	if wait.active(start, nil) {
		t.Fatal("uploads waited before any failure")
	}
	for index, delay := range []time.Duration{5 * time.Minute, 10 * time.Minute, 20 * time.Minute, 40 * time.Minute, 80 * time.Minute, 2 * time.Hour, 2 * time.Hour} {
		wait.failed(start)
		if !wait.active(start.Add(delay-time.Second), nil) || wait.active(start.Add(delay), nil) {
			t.Fatalf("failure %d did not wait %s", index+1, delay)
		}
	}
	before, after := start.Add(-time.Minute), start.Add(time.Minute)
	if !wait.active(start.Add(2*time.Minute), &before) || wait.active(start.Add(2*time.Minute), &after) {
		t.Fatal("only a verification after the failure should end the wait")
	}
	wait.succeeded()
	if wait.active(start, nil) {
		t.Fatal("uploads waited after a success")
	}
}

func TestSyncSnapshotBatchStopsWhenR2IsUnavailable(t *testing.T) {
	t.Parallel()
	snapshots := []core.Snapshot{{ID: "one"}, {ID: "two"}, {ID: "three"}}
	attempts, events := 0, 0
	result, _, err := syncSnapshotBatch(snapshots, func(core.Snapshot) error {
		attempts++
		return fmt.Errorf("upload: %w", remote.ErrUnavailable)
	}, func(core.Event) { events++ }, nil)
	if !errors.Is(err, remote.ErrUnavailable) || attempts != 1 || events != 1 {
		t.Fatalf("an outage was retried for every backup: attempts=%d events=%d err=%v", attempts, events, err)
	}
	if result.Eligible != 3 || result.Failed != 1 || result.Synced != 0 {
		t.Fatalf("unexpected result: %#v", result)
	}
}
