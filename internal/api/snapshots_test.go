package api

import (
	"testing"

	"github.com/saveknot/saveknot/internal/core"
)

func TestSummariesCompareEachBackupWithTheOneBefore(t *testing.T) {
	t.Parallel()
	file := func(source, path, hash string) core.SnapshotFile {
		return core.SnapshotFile{SourceKey: source, Path: path, Hash: hash}
	}
	summaries := summarizeSnapshots([]core.Snapshot{
		{ID: "new", Files: []core.SnapshotFile{file("a", "same", "1"), file("a", "edited", "2"), file("a", "added", "3"), file("b", "same", "9")}},
		{ID: "old", Files: []core.SnapshotFile{file("a", "same", "1"), file("a", "edited", "1"), file("a", "gone", "4")}},
	})
	newest := summaries[0]
	// The same path in another save location is a different file.
	if newest.Added != 2 || newest.Changed != 1 || newest.Removed != 1 || newest.FileCount != 4 || newest.First {
		t.Fatalf("unexpected newest summary: %#v", newest)
	}
	if oldest := summaries[1]; !oldest.First || oldest.Added != 3 {
		t.Fatalf("unexpected oldest summary: %#v", oldest)
	}
}
