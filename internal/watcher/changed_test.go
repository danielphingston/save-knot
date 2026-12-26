package watcher

import (
	"context"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestChangesAreReportedBeforeTheBackup(t *testing.T) {
	t.Parallel()
	root := t.TempDir()
	saves := filepath.Join(root, "saves")
	if err := os.Mkdir(saves, 0o700); err != nil {
		t.Fatal(err)
	}
	manager, err := New()
	if err != nil {
		t.Fatal(err)
	}
	changed := make(chan string, 16)
	manager.Start(context.Background(),
		func(_ context.Context, id string) { changed <- id },
		func(_ context.Context, id string) { t.Errorf("%s was backed up before its saves were quiet", id) })
	t.Cleanup(func() {
		if err := manager.Close(); err != nil {
			t.Error(err)
		}
	})
	manager.Reconcile([]Target{{GameID: "played", Path: saves}, {GameID: "missing", Path: filepath.Join(root, "missing")}})

	slot := filepath.Join(saves, "slot.sav")
	if id := writeUntilReported(t, slot, changed); id != "played" {
		t.Fatalf("%s has no saves that could change", id)
	}
	// More writes belong to the same change, and other files to none.
	writeSave(t, slot)
	writeSave(t, filepath.Join(root, "other.txt"))
	select {
	case id := <-changed:
		t.Fatalf("%s was reported again", id)
	case <-time.After(300 * time.Millisecond):
	}
}

func writeSave(t *testing.T, path string) {
	t.Helper()
	if err := os.WriteFile(path, []byte(time.Now().String()), 0o600); err != nil {
		t.Fatal(err)
	}
}

// writeUntilReported keeps writing, because watching starts a moment later.
func writeUntilReported(t *testing.T, path string, changed <-chan string) string {
	t.Helper()
	for range 100 {
		writeSave(t, path)
		select {
		case id := <-changed:
			return id
		case <-time.After(50 * time.Millisecond):
		}
	}
	t.Fatal("the change was not reported")
	return ""
}
