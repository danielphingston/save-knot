package database

import (
	"context"
	"path/filepath"
	"testing"
	"time"

	"github.com/saveknot/saveknot/internal/core"
)

func openPlayed(t *testing.T, path string) *Store {
	t.Helper()
	store, err := Open(context.Background(), path)
	if err != nil {
		t.Fatal(err)
	}
	return store
}

func lastTimes(t *testing.T, store *Store, id string) core.Game {
	t.Helper()
	game, err := store.Game(context.Background(), id)
	if err != nil {
		t.Fatal(err)
	}
	return game
}

func playedSnapshot(id string, created time.Time, modified ...time.Time) core.Snapshot {
	snapshot := core.Snapshot{Version: 1, ID: id, GameID: "game", CreatedAt: created, RemoteState: "local"}
	for _, at := range modified {
		snapshot.Files = append(snapshot.Files, core.SnapshotFile{Path: at.String(), Hash: "ab", Modified: at})
	}
	return snapshot
}

func TestLastChangeIsWhenSavesWereWritten(t *testing.T) {
	t.Parallel()
	ctx := context.Background()
	path := filepath.Join(t.TempDir(), "state.db")
	store := openPlayed(t, path)
	if err := store.UpsertGame(ctx, core.Game{ID: "game", DisplayName: "Game", Store: "custom"}); err != nil {
		t.Fatal(err)
	}
	backedUp := time.UnixMilli(1_760_000_000_000).UTC()
	written := backedUp.Add(-90 * 24 * time.Hour)
	// A scan often finds the saves before their first backup.
	if _, err := store.RecordSaveChange(ctx, "game", written); err != nil {
		t.Fatal(err)
	}
	if err := store.SaveSnapshot(ctx, playedSnapshot("a", backedUp, written.Add(-time.Hour), written)); err != nil {
		t.Fatal(err)
	}
	if game := lastTimes(t, store, "game"); !game.LastBackup.Equal(backedUp) || !game.LastChange.Equal(written) {
		t.Fatalf("a late first backup hides when the game was played: %v, %v", game.LastBackup, game.LastChange)
	}

	// Deleting a file changes the saves without a newer file.
	later := backedUp.Add(time.Hour)
	if err := store.SaveSnapshot(ctx, playedSnapshot("b", later, written.Add(-time.Hour))); err != nil {
		t.Fatal(err)
	}
	if game := lastTimes(t, store, "game"); !game.LastChange.Equal(later) {
		t.Fatalf("a deleted save is not a change: %v", game.LastChange)
	}

	news, err := store.RecordSaveChange(ctx, "game", later.Add(time.Minute))
	if err != nil || !news {
		t.Fatalf("newer change was not recorded: %v, %v", news, err)
	}
	if news, err := store.RecordSaveChange(ctx, "game", later); err != nil || news {
		t.Fatalf("an older change replaced a newer one: %v, %v", news, err)
	}

	// A database from an older version has no play times, and holds the time
	// of the backup as the last change.
	if _, err := store.db.ExecContext(ctx, `DELETE FROM snapshots WHERE id = 'b'`); err != nil {
		t.Fatal(err)
	}
	if _, err := store.db.ExecContext(ctx, `ALTER TABLE games DROP COLUMN last_played`); err != nil {
		t.Fatal(err)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
	store = openPlayed(t, path)
	t.Cleanup(func() {
		if err := store.Close(); err != nil {
			t.Error(err)
		}
	})
	if game := lastTimes(t, store, "game"); !game.LastChange.Equal(written) {
		t.Fatalf("the upgrade kept the time of the backup: %v", game.LastChange)
	}
}

func TestImpossibleFileTimesFallBackToTheBackup(t *testing.T) {
	t.Parallel()
	created := time.UnixMilli(1_760_000_000_000).UTC()
	for name, snapshot := range map[string]core.Snapshot{
		"no files": playedSnapshot("a", created), "no time": playedSnapshot("a", created, time.Time{}),
		"future": playedSnapshot("a", created, created.Add(time.Hour)),
	} {
		if got := newestChange(snapshot); !got.Equal(created) {
			t.Errorf("%s: got %v", name, got)
		}
	}
}

func TestSteamPlayTimesOnlyMoveForward(t *testing.T) {
	t.Parallel()
	ctx := context.Background()
	store := openPlayed(t, filepath.Join(t.TempDir(), "state.db"))
	t.Cleanup(func() {
		if err := store.Close(); err != nil {
			t.Error(err)
		}
	})
	for _, game := range []core.Game{
		{ID: "steam-game", DisplayName: "A", Store: "steam", StoreID: "10"},
		{ID: "gog-game", DisplayName: "B", Store: "gog", StoreID: "10"},
	} {
		if err := store.UpsertGame(ctx, game); err != nil {
			t.Fatal(err)
		}
	}
	played := time.UnixMilli(1_760_000_000_000).UTC()
	for step, want := range []string{"steam-game", ""} {
		if id, err := store.RecordSteamPlayed(ctx, "10", played); err != nil || id != want {
			t.Fatalf("step %d: %q, %v", step, id, err)
		}
	}
	if id, err := store.RecordSteamPlayed(ctx, "99", played); err != nil || id != "" {
		t.Fatalf("unknown app: %q, %v", id, err)
	}
	if game := lastTimes(t, store, "steam-game"); game.LastPlayed == nil || !game.LastPlayed.Equal(played) {
		t.Fatalf("play time was not saved: %v", game.LastPlayed)
	}
	if game := lastTimes(t, store, "gog-game"); game.LastPlayed != nil {
		t.Fatalf("another store's game was marked as played: %v", game.LastPlayed)
	}
}
