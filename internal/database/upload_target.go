package database

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"

	"github.com/saveknot/saveknot/internal/core"
)

// RequeueSnapshotsFromOtherTargets marks snapshots as local again when their
// data was uploaded to a different bucket or prefix than target. Without this,
// connecting a new bucket would report old backups as synced although the new
// bucket holds none of them. Snapshots whose data is not on this device keep
// their state because there is nothing here to upload.
func (s *Store) RequeueSnapshotsFromOtherTargets(ctx context.Context, target string) (count int, err error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return 0, fmt.Errorf("begin snapshot requeue: %w", err)
	}
	committed := false
	defer func() {
		if !committed {
			err = errors.Join(err, tx.Rollback())
		}
	}()
	snapshots, err := snapshotsUploadedElsewhere(ctx, tx, target)
	if err != nil {
		return 0, err
	}
	for _, snapshot := range snapshots {
		snapshot.RemoteState = "local"
		manifest, err := json.Marshal(snapshot)
		if err != nil {
			return 0, fmt.Errorf("encode requeued snapshot %q: %w", snapshot.ID, err)
		}
		if _, err := tx.ExecContext(ctx, `UPDATE snapshots SET remote_state = 'local', manifest = ? WHERE id = ?`, manifest, snapshot.ID); err != nil {
			return 0, fmt.Errorf("requeue snapshot %q: %w", snapshot.ID, err)
		}
	}
	if err := tx.Commit(); err != nil {
		return 0, fmt.Errorf("commit snapshot requeue: %w", err)
	}
	committed = true
	return len(snapshots), nil
}

func snapshotsUploadedElsewhere(ctx context.Context, tx *sql.Tx, target string) (snapshots []core.Snapshot, err error) {
	rows, err := tx.QueryContext(ctx, `SELECT s.manifest FROM snapshots s
		WHERE s.remote_state = 'synced'
		AND NOT EXISTS (SELECT 1 FROM snapshot_blobs r LEFT JOIN blobs b ON b.hash = r.hash WHERE r.snapshot_id = s.id AND b.hash IS NULL)
		AND EXISTS (SELECT 1 FROM snapshot_blobs r JOIN blobs b ON b.hash = r.hash WHERE r.snapshot_id = s.id AND b.uploaded_to NOT IN ('', ?))`, target)
	if err != nil {
		return nil, fmt.Errorf("list snapshots uploaded elsewhere: %w", err)
	}
	defer func() { err = errors.Join(err, rows.Close()) }()
	for rows.Next() {
		var data []byte
		if err := rows.Scan(&data); err != nil {
			return nil, fmt.Errorf("scan snapshot uploaded elsewhere: %w", err)
		}
		var snapshot core.Snapshot
		if err := json.Unmarshal(data, &snapshot); err != nil {
			return nil, fmt.Errorf("decode snapshot uploaded elsewhere: %w", err)
		}
		snapshots = append(snapshots, snapshot)
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("iterate snapshots uploaded elsewhere: %w", err)
	}
	return snapshots, nil
}
