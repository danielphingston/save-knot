package snapshot

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"testing"

	"github.com/saveknot/saveknot/internal/core"
	"github.com/saveknot/saveknot/internal/database"
)

func TestUnchangedSavesAreNotWrittenAgainAndEmptyBlobsAreReplaced(t *testing.T) {
	t.Parallel()
	ctx := context.Background()
	root := t.TempDir()
	store, err := database.Open(ctx, filepath.Join(root, "state.db"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := store.Close(); err != nil {
			t.Error(err)
		}
	})
	saves, blobs := filepath.Join(root, "saves"), filepath.Join(root, "blobs")
	if err := os.MkdirAll(saves, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(saves, "slot.dat"), []byte("progress"), 0o600); err != nil {
		t.Fatal(err)
	}
	game := core.Game{ID: "game-a", DisplayName: "Game A", Store: "custom", Enabled: true}
	if err := store.UpsertGame(ctx, game); err != nil {
		t.Fatal(err)
	}
	if err := store.AddPath(ctx, core.GamePath{ID: "path-a", GameID: game.ID, Source: "custom", Template: saves, Resolved: saves, Enabled: true}); err != nil {
		t.Fatal(err)
	}
	service := New(store, store, blobs, "device-a")
	first, err := service.Create(ctx, game)
	if err != nil {
		t.Fatal(err)
	}
	staging := filepath.Join(blobs, ".staging")
	if err := os.RemoveAll(staging); err != nil {
		t.Fatal(err)
	}
	if _, err := service.Create(ctx, game); !errors.Is(err, ErrUnchanged) {
		t.Fatalf("unchanged save returned %v", err)
	}
	if _, err := os.Stat(staging); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("an unchanged save was compressed and written again: %v", err)
	}

	hash := first.Files[0].Hash
	blobPath := filepath.Join(blobs, hash[:2], hash+".zst")
	if err := os.Truncate(blobPath, 0); err != nil {
		t.Fatal(err)
	}
	game.Notes = "forces a new snapshot of the same files"
	if _, err := service.Create(ctx, game); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(blobPath)
	if err != nil || info.Size() == 0 {
		t.Fatalf("a blob lost to a power cut was trusted: %v, %v", info, err)
	}
}
