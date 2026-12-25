package remote

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/saveknot/saveknot/internal/core"
)

type httpFailure struct{ status int }

func (e httpFailure) Error() string       { return fmt.Sprintf("status %d", e.status) }
func (e httpFailure) HTTPStatusCode() int { return e.status }

func TestServiceErrorSeparatesOutagesFromSingleObjects(t *testing.T) {
	t.Parallel()
	tests := map[string]struct {
		err         error
		unavailable bool
	}{
		"no response":    {errors.New("dial tcp: no route to host"), true},
		"rejected token": {httpFailure{403}, true},
		"throttled":      {httpFailure{429}, true},
		"outage":         {httpFailure{503}, true},
		"missing object": {httpFailure{404}, false},
		"bad request":    {httpFailure{400}, false},
	}
	for name, test := range tests {
		t.Run(name, func(t *testing.T) {
			t.Parallel()
			err := serviceError("upload", fmt.Errorf("sdk: %w", test.err))
			if errors.Is(err, ErrUnavailable) != test.unavailable || !errors.Is(err, test.err) {
				t.Fatalf("unexpected classification: %v", err)
			}
		})
	}
}

func TestSyncUploadsMetadataOnlyWhenItChanges(t *testing.T) {
	t.Parallel()
	path := filepath.Join(t.TempDir(), "blob.zst")
	if err := os.WriteFile(path, []byte("compressed"), 0o600); err != nil {
		t.Fatal(err)
	}
	syncer := NewSyncer(&syncRepoFake{path: path})
	writer := &objectWriterFake{}
	upload := func(id, notes string) {
		t.Helper()
		snapshot := core.Snapshot{ID: id, GameID: "game-a", Metadata: core.PortableGameMetadata{Notes: notes}}
		if err := syncer.Upload(context.Background(), writer, snapshot); err != nil {
			t.Fatal(err)
		}
	}
	upload("one", "same")
	upload("two", "same")
	upload("three", "edited")
	sent := 0
	for _, key := range writer.keys {
		if strings.HasSuffix(key, "metadata.json") {
			sent++
		}
	}
	if sent != 2 || len(writer.keys) != 5 {
		t.Fatalf("metadata was uploaded %d times: %v", sent, writer.keys)
	}
}

func manifest(t *testing.T, gameID, id string) []byte {
	t.Helper()
	data, err := json.Marshal(core.Snapshot{Version: 1, ID: id, GameID: gameID, GameName: "Game"})
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestReconcilerImportsTheRestWhenOneManifestIsDamaged(t *testing.T) {
	t.Parallel()
	catalog := &remoteCatalogFake{data: map[string][]byte{
		"games/game-a/snapshots/damaged.json": []byte("{not json"),
		"games/game-a/snapshots/foreign.json": manifest(t, "game-b", "other"),
		"games/game-a/snapshots/good.json":    manifest(t, "game-a", "good"),
	}}
	for _, key := range []string{"games/game-a/snapshots/damaged.json", "games/game-a/snapshots/foreign.json", "games/game-a/snapshots/good.json"} {
		catalog.objects = append(catalog.objects, Object{Key: key, Size: int64(len(catalog.data[key]))})
	}
	repository := &reconciliationRepoFake{}
	result, err := NewReconciler(repository).Reconcile(context.Background(), catalog)
	var invalid *InvalidObjectsError
	if !errors.As(err, &invalid) || len(invalid.Problems) != 2 || result.Invalid != 2 {
		t.Fatalf("damaged manifests were not reported: result=%#v err=%v", result, err)
	}
	if len(repository.snapshots) != 1 || repository.snapshots[0].ID != "good" {
		t.Fatalf("valid history was not imported: %#v", repository.snapshots)
	}
}
