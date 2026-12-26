package app

import (
	"context"
	"log/slog"
	"time"

	"github.com/saveknot/saveknot/internal/core"
	"github.com/saveknot/saveknot/internal/discovery"
	"github.com/saveknot/saveknot/internal/snapshot"
)

// gameActive is sent when a game was just played or its saves were written.
const gameActive = "game.active"

// savesChanged runs as soon as a watched save is written, before its backup.
func (c *Coordinator) savesChanged(ctx context.Context, gameID string) {
	c.recordSaveChange(ctx, gameID, time.Now().UTC())
}

func (c *Coordinator) recordSaveChange(ctx context.Context, gameID string, changed time.Time) {
	news, err := c.gameState.RecordSaveChange(ctx, gameID, changed)
	if err != nil {
		slog.Warn("record save change", "game_id", gameID, "error", err)
		return
	}
	if news {
		c.events.PublishContext(ctx, core.Event{Type: gameActive, GameID: gameID})
	}
}

// refreshPlayed learns when games were last played. Steam keeps that time in
// the manifests discovery reads anyway. All of it stays on this device.
func (c *Coordinator) refreshPlayed(ctx context.Context) {
	installed, err := discovery.DiscoverSteam(ctx, discovery.SteamRoots(c.settings.Config().SteamRoots))
	if err != nil {
		slog.Warn("read Steam play times", "error", err)
		return
	}
	c.recordSteamPlayed(ctx, installed)
}

// refreshPlayedForViewers keeps play times current while someone is looking.
// Reading Steam's files is not worth it otherwise.
func (c *Coordinator) refreshPlayedForViewers(ctx context.Context) {
	if c.events.Watched() {
		c.refreshPlayed(ctx)
	}
}

func (c *Coordinator) recordSteamPlayed(ctx context.Context, installed []discovery.SteamGame) {
	for _, game := range installed {
		if game.LastPlayed.IsZero() {
			continue
		}
		gameID, err := c.gameState.RecordSteamPlayed(ctx, game.AppID, game.LastPlayed)
		if err != nil {
			slog.Warn("record Steam play time", "app_id", game.AppID, "error", err)
			return
		}
		if gameID != "" {
			c.events.PublishContext(ctx, core.Event{Type: gameActive, GameID: gameID})
		}
	}
}

// refreshUnwatchedChanges looks at the saves of games nothing else reports on:
// those with manual backups, and those that were never backed up.
func (c *Coordinator) refreshUnwatchedChanges(ctx context.Context) {
	games, err := c.repository.ListGames(ctx)
	if err != nil {
		slog.Warn("list games for save changes", "error", err)
		return
	}
	now := time.Now().UTC()
	for _, game := range games {
		if ctx.Err() != nil {
			return
		}
		if game.Enabled && game.LastChange != nil {
			continue
		}
		paths, err := c.repository.GamePaths(ctx, game.ID)
		if err != nil {
			slog.Warn("list save paths for save changes", "game_id", game.ID, "error", err)
			continue
		}
		var newest time.Time
		for _, path := range paths {
			if !path.Enabled {
				continue
			}
			if changed := snapshot.NewestChange(path.Resolved); changed.After(newest) && !changed.After(now) {
				newest = changed
			}
		}
		if !newest.IsZero() {
			c.recordSaveChange(ctx, game.ID, newest.UTC())
		}
	}
}
