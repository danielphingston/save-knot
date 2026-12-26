package database

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"time"

	"github.com/saveknot/saveknot/internal/core"
)

// newestChange returns when the newest file in a snapshot was written. Games
// are often backed up long after they were played, for example all at once
// when SaveKnot is set up, so the time of the backup says little about that.
func newestChange(snapshot core.Snapshot) time.Time {
	var newest time.Time
	for _, file := range snapshot.Files {
		if file.Modified.After(newest) {
			newest = file.Modified
		}
	}
	if newest.UnixMilli() <= 0 || newest.After(snapshot.CreatedAt) {
		return snapshot.CreatedAt
	}
	return newest
}

// changedSincePrevious returns when the saves in a new snapshot changed. If no
// file is newer than in the snapshot before, one was deleted or replaced by an
// older one. Files do not say when, only that it was before this backup.
func changedSincePrevious(ctx context.Context, tx *sql.Tx, snapshot core.Snapshot) (time.Time, error) {
	changed := newestChange(snapshot)
	var manifest []byte
	err := tx.QueryRowContext(ctx, `SELECT manifest FROM snapshots WHERE game_id = ? ORDER BY created_at DESC, id DESC LIMIT 1`, snapshot.GameID).Scan(&manifest)
	if errors.Is(err, sql.ErrNoRows) {
		return changed, nil
	}
	if err != nil {
		return time.Time{}, fmt.Errorf("read previous snapshot of game %q: %w", snapshot.GameID, err)
	}
	var previous core.Snapshot
	if json.Unmarshal(manifest, &previous) == nil && !newestChange(previous).Before(changed) {
		return snapshot.CreatedAt, nil
	}
	return changed, nil
}

// ensurePlayedColumn adds the play time. Older versions stored the time of the
// last backup as the last change, so that is corrected in the same step.
func (s *Store) ensurePlayedColumn(ctx context.Context) error {
	added, err := s.ensureGameColumn(ctx, "last_played", `ALTER TABLE games ADD COLUMN last_played INTEGER`)
	if err != nil || !added {
		return err
	}
	rows, err := s.db.QueryContext(ctx, `SELECT game_id, manifest FROM snapshots s
		WHERE id = (SELECT id FROM snapshots WHERE game_id = s.game_id ORDER BY created_at DESC, id DESC LIMIT 1)`)
	if err != nil {
		return fmt.Errorf("list newest snapshots: %w", err)
	}
	changes := make(map[string]time.Time)
	for rows.Next() {
		var gameID string
		var manifest []byte
		if err := rows.Scan(&gameID, &manifest); err != nil {
			return fmt.Errorf("scan newest snapshot: %w", errors.Join(err, rows.Close()))
		}
		var snapshot core.Snapshot
		if json.Unmarshal(manifest, &snapshot) == nil && !snapshot.CreatedAt.IsZero() {
			changes[gameID] = newestChange(snapshot)
		}
	}
	if err := errors.Join(rows.Err(), rows.Close()); err != nil {
		return fmt.Errorf("list newest snapshots: %w", err)
	}
	for gameID, changed := range changes {
		if _, err := s.db.ExecContext(ctx, `UPDATE games SET last_change = ? WHERE id = ?`, changed.UnixMilli(), gameID); err != nil {
			return fmt.Errorf("correct last change of game %q: %w", gameID, err)
		}
	}
	return nil
}

// RecordSaveChange notes that a game's saves were written at a time. It
// reports whether that is news.
func (s *Store) RecordSaveChange(ctx context.Context, gameID string, changed time.Time) (bool, error) {
	result, err := s.db.ExecContext(ctx, `UPDATE games SET last_change = ? WHERE id = ? AND (last_change IS NULL OR last_change < ?)`,
		changed.UnixMilli(), gameID, changed.UnixMilli())
	if err != nil {
		return false, fmt.Errorf("record save change of game %q: %w", gameID, err)
	}
	count, err := result.RowsAffected()
	return count > 0, err
}

// RecordSteamPlayed notes when Steam last ran a game. It returns the game's ID
// when that is news, and an empty one otherwise.
func (s *Store) RecordSteamPlayed(ctx context.Context, appID string, played time.Time) (string, error) {
	rows, err := s.db.QueryContext(ctx, `UPDATE games SET last_played = ? WHERE store = 'steam' AND store_id = ? AND (last_played IS NULL OR last_played < ?) RETURNING id`,
		played.UnixMilli(), appID, played.UnixMilli())
	if err != nil {
		return "", fmt.Errorf("record play time of Steam game %q: %w", appID, err)
	}
	var gameID string
	for rows.Next() {
		if err := rows.Scan(&gameID); err != nil {
			return "", fmt.Errorf("scan played Steam game: %w", errors.Join(err, rows.Close()))
		}
	}
	if err := errors.Join(rows.Err(), rows.Close()); err != nil {
		return "", fmt.Errorf("record play time of Steam game %q: %w", appID, err)
	}
	return gameID, nil
}
