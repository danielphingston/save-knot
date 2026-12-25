package remote

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"path"
	"regexp"
	"strings"
	"time"

	"github.com/saveknot/saveknot/internal/core"
)

const maxRemoteManifestSize = 8 << 20

type remoteCatalog interface {
	List(context.Context, string) ([]Object, error)
	Get(context.Context, string) (io.ReadCloser, int64, error)
}

type reconciliationRepository interface {
	EnsureRemoteGame(context.Context, core.Game) error
	HasSnapshot(context.Context, string) (bool, error)
	ImportSnapshot(context.Context, core.Snapshot) error
}

type ReconcileResult struct {
	Objects   int `json:"objects"`
	Snapshots int `json:"snapshots"`
	Skipped   int `json:"skipped"`
	Games     int `json:"games"`
	Invalid   int `json:"invalid"`
}

// InvalidObjectsError lists remote objects that were skipped because they are
// not usable snapshot manifests. Every valid snapshot was still imported.
type InvalidObjectsError struct {
	Problems []error
}

func (e *InvalidObjectsError) Error() string {
	return fmt.Sprintf("skipped %d unreadable remote snapshots: %v", len(e.Problems), errors.Join(e.Problems...))
}

func (e *InvalidObjectsError) Unwrap() []error {
	return e.Problems
}

type Reconciler struct {
	repository reconciliationRepository
}

func NewReconciler(repository reconciliationRepository) *Reconciler {
	return &Reconciler{repository: repository}
}

// Reconcile imports every remote snapshot this device does not know yet. One
// damaged or foreign object must not hide the rest of the history, so unusable
// objects are skipped and returned as an InvalidObjectsError.
func (r *Reconciler) Reconcile(ctx context.Context, catalog remoteCatalog) (ReconcileResult, error) {
	objects, err := catalog.List(ctx, "games/")
	if err != nil {
		return ReconcileResult{}, err
	}
	result := ReconcileResult{Objects: len(objects)}
	games := make(map[string]struct{})
	var problems []error
	for _, object := range objects {
		if !strings.Contains(object.Key, "/snapshots/") || path.Ext(object.Key) != ".json" {
			continue
		}
		gameID, snapshotID, ok := snapshotObjectIdentity(object.Key)
		if !ok {
			problems = append(problems, fmt.Errorf("remote snapshot object %q has an invalid key", object.Key))
			continue
		}
		exists, err := r.repository.HasSnapshot(ctx, snapshotID)
		if err != nil {
			return result, fmt.Errorf("check local snapshot %q: %w", snapshotID, err)
		}
		if exists {
			games[gameID] = struct{}{}
			result.Skipped++
			continue
		}
		snapshot, err := readIdentifiedSnapshot(ctx, catalog, object, gameID, snapshotID)
		if errors.Is(err, ErrUnavailable) || ctx.Err() != nil {
			return result, errors.Join(err, ctx.Err())
		}
		if err != nil {
			problems = append(problems, err)
			continue
		}
		if err := r.importSnapshot(ctx, snapshot); err != nil {
			return result, err
		}
		games[snapshot.GameID] = struct{}{}
		result.Snapshots++
	}
	result.Games = len(games)
	result.Invalid = len(problems)
	if len(problems) > 0 {
		return result, &InvalidObjectsError{Problems: problems}
	}
	return result, nil
}

// readIdentifiedSnapshot rejects a manifest that claims to be another snapshot
// than the one its object key names.
func readIdentifiedSnapshot(ctx context.Context, catalog remoteCatalog, object Object, gameID, snapshotID string) (core.Snapshot, error) {
	snapshot, err := readRemoteSnapshot(ctx, catalog, object)
	if err != nil {
		return core.Snapshot{}, err
	}
	if snapshot.GameID != gameID || snapshot.ID != snapshotID {
		return core.Snapshot{}, fmt.Errorf("remote snapshot %q identity does not match its object key", object.Key)
	}
	return snapshot, nil
}

func (r *Reconciler) importSnapshot(ctx context.Context, snapshot core.Snapshot) error {
	now := time.Now().UTC()
	game := core.Game{
		ID: snapshot.GameID, CatalogID: snapshot.GameID, CatalogName: snapshot.GameName,
		DisplayName: firstMetadataName(snapshot), Image: snapshot.Metadata.Image, Notes: snapshot.Metadata.Notes,
		Store: "remote", Enabled: false, LastSeen: &now,
	}
	if err := r.repository.EnsureRemoteGame(ctx, game); err != nil {
		return fmt.Errorf("register remote game %q: %w", snapshot.GameID, err)
	}
	return r.repository.ImportSnapshot(ctx, snapshot)
}

func snapshotObjectIdentity(key string) (string, string, bool) {
	parts := strings.Split(key, "/")
	if len(parts) != 4 || parts[0] != "games" || parts[2] != "snapshots" || path.Ext(parts[3]) != ".json" {
		return "", "", false
	}
	gameID := parts[1]
	snapshotID := strings.TrimSuffix(parts[3], ".json")
	if !objectIDPattern.MatchString(gameID) || !objectIDPattern.MatchString(snapshotID) {
		return "", "", false
	}
	return gameID, snapshotID, true
}

func firstMetadataName(snapshot core.Snapshot) string {
	if snapshot.Metadata.DisplayName != "" {
		return snapshot.Metadata.DisplayName
	}
	return snapshot.GameName
}

func readRemoteSnapshot(ctx context.Context, catalog remoteCatalog, object Object) (core.Snapshot, error) {
	if object.Size > maxRemoteManifestSize {
		return core.Snapshot{}, fmt.Errorf("remote snapshot manifest %q exceeds %d bytes", object.Key, maxRemoteManifestSize)
	}
	body, _, err := catalog.Get(ctx, object.Key)
	if err != nil {
		return core.Snapshot{}, err
	}
	data, readErr := io.ReadAll(io.LimitReader(body, maxRemoteManifestSize+1))
	closeErr := body.Close()
	if err := errors.Join(readErr, closeErr); err != nil {
		return core.Snapshot{}, fmt.Errorf("read remote snapshot %q: %w", object.Key, err)
	}
	if len(data) > maxRemoteManifestSize {
		return core.Snapshot{}, fmt.Errorf("remote snapshot manifest %q exceeds %d bytes", object.Key, maxRemoteManifestSize)
	}
	var snapshot core.Snapshot
	if err := json.Unmarshal(data, &snapshot); err != nil {
		return core.Snapshot{}, fmt.Errorf("decode remote snapshot %q: %w", object.Key, err)
	}
	if snapshot.Version != 1 || snapshot.ID == "" || snapshot.GameID == "" || snapshot.GameName == "" {
		return core.Snapshot{}, fmt.Errorf("remote snapshot %q has invalid identity or version", object.Key)
	}
	for _, file := range snapshot.Files {
		clean := path.Clean(file.Path)
		if (!file.RootFile && (clean == "." || clean == ".." || strings.HasPrefix(clean, "../") || strings.HasPrefix(file.Path, "/"))) || !sha256Pattern.MatchString(file.Hash) {
			return core.Snapshot{}, fmt.Errorf("remote snapshot %q contains an unsafe file entry", object.Key)
		}
	}
	if snapshot.Registry != nil && !sha256Pattern.MatchString(snapshot.Registry.Hash) {
		return core.Snapshot{}, fmt.Errorf("remote snapshot %q contains an unsafe registry entry", object.Key)
	}
	snapshot.RemoteState = "synced"
	return snapshot, nil
}

var (
	sha256Pattern   = regexp.MustCompile(`^[a-fA-F0-9]{64}$`)
	objectIDPattern = regexp.MustCompile(`^[A-Za-z0-9_-]{1,128}$`)
)
