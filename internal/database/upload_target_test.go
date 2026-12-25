package database

import (
	"context"
	"errors"
	"path/filepath"
	"testing"
	"time"

	"github.com/saveknot/saveknot/internal/core"
)

// saveUploaded stores a synced backup with one file. Without a target, the file
// itself is only in R2.
func saveUploaded(t *testing.T, store *Store, id, hash, target string) {
	t.Helper()
	ctx := context.Background()
	snapshot := core.Snapshot{ID: id, GameID: "game", CreatedAt: time.Now(), Files: []core.SnapshotFile{{Path: "slot", Hash: hash}}, RemoteState: "synced"}
	if target == "" {
		if err := store.ImportSnapshot(ctx, snapshot); err != nil {
			t.Fatal(err)
		}
		return
	}
	if err := errors.Join(
		store.SaveBlob(ctx, hash, filepath.Join(t.TempDir(), hash), 1, 1),
		store.MarkBlobUploaded(ctx, hash, target),
		store.SaveSnapshot(ctx, snapshot),
	); err != nil {
		t.Fatal(err)
	}
}

func TestSwitchingBucketsQueuesOldBackupsAgain(t *testing.T) {
	t.Parallel()
	ctx := context.Background()
	root := t.TempDir()
	store, err := Open(ctx, filepath.Join(root, "state.db"))
	if err != nil {
		t.Fatal(err)
	}
	cleanupStoreOnTestExit(t, store)
	game := core.Game{ID: "game", DisplayName: "Game", Store: "custom", Enabled: true, SyncEnabled: true}
	if err := store.UpsertGame(ctx, game); err != nil {
		t.Fatal(err)
	}
	const old, current = "account/old/saveknot", "account/new/saveknot"
	saveUploaded(t, store, "elsewhere", "aa", old)
	saveUploaded(t, store, "here", "bb", current)
	saveUploaded(t, store, "only-remote", "cc", "")

	count, err := store.RequeueSnapshotsFromOtherTargets(ctx, current)
	if err != nil || count != 1 {
		t.Fatalf("requeued %d backups: %v", count, err)
	}
	for id, want := range map[string]string{"elsewhere": "local", "here": "synced", "only-remote": "synced"} {
		snapshot, err := store.Snapshot(ctx, id)
		if err != nil || snapshot.RemoteState != want {
			t.Fatalf("%s is %q, want %q: %v", id, snapshot.RemoteState, want, err)
		}
	}
}

func TestSnapshotWithPreviousStaysInsideItsGame(t *testing.T) {
	t.Parallel()
	ctx := context.Background()
	store, err := Open(ctx, filepath.Join(t.TempDir(), "state.db"))
	if err != nil {
		t.Fatal(err)
	}
	cleanupStoreOnTestExit(t, store)
	start := time.Unix(1_700_000_000, 0)
	for index, snapshot := range []core.Snapshot{{ID: "a1", GameID: "a"}, {ID: "b1", GameID: "b"}, {ID: "a2", GameID: "a"}} {
		if err := store.UpsertGame(ctx, core.Game{ID: snapshot.GameID, DisplayName: snapshot.GameID, Store: "custom"}); err != nil {
			t.Fatal(err)
		}
		snapshot.CreatedAt, snapshot.RemoteState = start.Add(time.Duration(index)*time.Hour), "local"
		if err := store.SaveSnapshot(ctx, snapshot); err != nil {
			t.Fatal(err)
		}
	}
	current, previous, err := store.SnapshotWithPrevious(ctx, "a", "a2")
	if err != nil || current.ID != "a2" || previous == nil || previous.ID != "a1" {
		t.Fatalf("unexpected pair: %#v %#v %v", current, previous, err)
	}
	if _, previous, err := store.SnapshotWithPrevious(ctx, "a", "a1"); err != nil || previous != nil {
		t.Fatalf("the oldest backup has a predecessor: %#v %v", previous, err)
	}
	if _, _, err := store.SnapshotWithPrevious(ctx, "b", "a2"); !errors.Is(err, core.ErrSnapshotNotFound) {
		t.Fatalf("a backup was readable through another game: %v", err)
	}
}
