package api

import (
	"context"
	"errors"
	"net/http"
	"path/filepath"
	"time"

	"github.com/saveknot/saveknot/internal/core"
	"github.com/saveknot/saveknot/internal/snapshot"
)

// snapshotSummary describes a backup without its file list, so opening a game
// does not transfer every file of every backup it ever had.
type snapshotSummary struct {
	ID           string    `json:"id"`
	DeviceID     string    `json:"deviceId"`
	CreatedAt    time.Time `json:"createdAt"`
	OriginalSize int64     `json:"originalSize"`
	StoredSize   int64     `json:"storedSize"`
	RemoteState  string    `json:"remoteState"`
	FileCount    int       `json:"fileCount"`
	Registry     bool      `json:"registry"`
	First        bool      `json:"first"`
	Added        int       `json:"added"`
	Changed      int       `json:"changed"`
	Removed      int       `json:"removed"`
}

type snapshotFileDetail struct {
	Path     string    `json:"path"`
	Location string    `json:"location"`
	State    string    `json:"state"`
	Hash     string    `json:"hash"`
	Size     int64     `json:"size"`
	Mode     uint32    `json:"mode"`
	Modified time.Time `json:"modified"`
}

const (
	fileAdded     = "added"
	fileChanged   = "changed"
	fileUnchanged = "unchanged"
	fileRemoved   = "removed"
)

// summarizeSnapshots expects the newest snapshot first.
func summarizeSnapshots(snapshots []core.Snapshot) []snapshotSummary {
	summaries := make([]snapshotSummary, 0, len(snapshots))
	for index, current := range snapshots {
		summary := snapshotSummary{
			ID: current.ID, DeviceID: current.DeviceID, CreatedAt: current.CreatedAt,
			OriginalSize: current.OriginalSize, StoredSize: current.StoredSize, RemoteState: current.RemoteState,
			FileCount: len(current.Files), Registry: current.Registry != nil,
		}
		var previous []core.SnapshotFile
		if index+1 < len(snapshots) {
			previous = snapshots[index+1].Files
		} else {
			summary.First = true
		}
		for _, change := range compareFiles(current.Files, previous) {
			switch change.state {
			case fileAdded:
				summary.Added++
			case fileChanged:
				summary.Changed++
			case fileRemoved:
				summary.Removed++
			}
		}
		summaries = append(summaries, summary)
	}
	return summaries
}

type fileChange struct {
	file  core.SnapshotFile
	state string
}

func compareFiles(current, previous []core.SnapshotFile) []fileChange {
	identity := func(file core.SnapshotFile) string { return file.SourceKey + "\x00" + file.Path }
	remaining := make(map[string]string, len(previous))
	for _, file := range previous {
		remaining[identity(file)] = file.Hash
	}
	changes := make([]fileChange, 0, len(current))
	for _, file := range current {
		hash, existed := remaining[identity(file)]
		delete(remaining, identity(file))
		state := fileAdded
		if existed && hash == file.Hash {
			state = fileUnchanged
		} else if existed {
			state = fileChanged
		}
		changes = append(changes, fileChange{file: file, state: state})
	}
	for _, file := range previous {
		if _, left := remaining[identity(file)]; left {
			changes = append(changes, fileChange{file: file, state: fileRemoved})
		}
	}
	return changes
}

func (s *Server) snapshotDetail(writer http.ResponseWriter, request *http.Request) {
	reader, ok := s.reader.(snapshotReader)
	if !ok {
		http.NotFound(writer, request)
		return
	}
	gameID := request.PathValue("id")
	current, previous, err := reader.SnapshotWithPrevious(request.Context(), gameID, request.PathValue("snapshot"))
	if errors.Is(err, core.ErrSnapshotNotFound) {
		writeError(writer, http.StatusNotFound, core.ErrSnapshotNotFound)
		return
	}
	if err != nil {
		writeError(writer, http.StatusInternalServerError, err)
		return
	}
	locations, err := s.saveLocations(request.Context(), gameID)
	if err != nil {
		writeError(writer, http.StatusInternalServerError, err)
		return
	}
	var previousFiles []core.SnapshotFile
	if previous != nil {
		previousFiles = previous.Files
	}
	changes := compareFiles(current.Files, previousFiles)
	files := make([]snapshotFileDetail, 0, len(changes))
	restorable := true
	for _, change := range changes {
		location, configured := locations[change.file.SourceKey]
		if !configured && change.state != fileRemoved {
			restorable = false
		}
		files = append(files, snapshotFileDetail{
			Path: change.file.Path, Location: location, State: change.state, Hash: change.file.Hash,
			Size: change.file.Size, Mode: change.file.Mode, Modified: change.file.Modified,
		})
	}
	var registryKeys []string
	if current.Registry != nil {
		registryKeys = current.Registry.Keys
	}
	writeJSON(writer, http.StatusOK, map[string]any{
		"id": current.ID, "files": files, "registryKeys": registryKeys, "restorable": restorable,
	})
}

// saveLocations maps the location keys inside snapshots to enabled folders on
// this device.
func (s *Server) saveLocations(ctx context.Context, gameID string) (map[string]string, error) {
	paths, err := s.sources.GamePaths(ctx, gameID)
	if err != nil {
		return nil, err
	}
	locations := make(map[string]string, len(paths))
	for _, path := range paths {
		if path.Enabled {
			locations[snapshot.SourceKey(path)] = filepath.Clean(path.Resolved)
		}
	}
	return locations, nil
}
