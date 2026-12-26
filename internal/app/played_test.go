package app

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/saveknot/saveknot/internal/core"
	"github.com/saveknot/saveknot/internal/discovery"
)

func steamGames(t *testing.T, root string) []discovery.SteamGame {
	t.Helper()
	games, err := discovery.DiscoverSteam(context.Background(), []string{root})
	if err != nil {
		t.Fatal(err)
	}
	return games
}

func TestPlayTimesComeFromSteamAndSaveFiles(t *testing.T) {
	application, paths := buildBackupTestApplication(t)
	ctx := context.Background()
	t.Setenv("HOME", t.TempDir())
	steam := filepath.Join(paths.Root, "steam")
	if err := os.MkdirAll(filepath.Join(steam, "steamapps"), 0o700); err != nil {
		t.Fatal(err)
	}
	played := time.Now().Add(-3 * time.Hour).Truncate(time.Second)
	manifest := fmt.Sprintf("\"AppState\"\n{\n\t\"appid\"\t\t\"42\"\n\t\"name\"\t\t\"Played\"\n\t\"installdir\"\t\t\"Played\"\n\t\"LastPlayed\"\t\t\"%d\"\n}", played.Unix())
	if err := os.WriteFile(filepath.Join(steam, "steamapps", "appmanifest_42.acf"), []byte(manifest), 0o600); err != nil {
		t.Fatal(err)
	}
	saves := filepath.Join(paths.Root, "manual-saves")
	if err := os.MkdirAll(saves, 0o700); err != nil {
		t.Fatal(err)
	}
	written := time.Now().Add(-50 * time.Hour).Truncate(time.Second)
	slot := filepath.Join(saves, "slot.sav")
	if err := os.WriteFile(slot, []byte("save"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chtimes(slot, written, written); err != nil {
		t.Fatal(err)
	}
	for _, game := range []core.Game{
		{ID: "steam-game", DisplayName: "Played", Store: "steam", StoreID: "42", Enabled: true},
		{ID: "manual-game", DisplayName: "Manual", Store: "custom"},
	} {
		if err := application.database.UpsertGame(ctx, game); err != nil {
			t.Fatal(err)
		}
	}
	if err := application.database.AddPath(ctx, core.GamePath{ID: "p", GameID: "manual-game", Source: "custom", Template: saves, Resolved: saves, Enabled: true}); err != nil {
		t.Fatal(err)
	}
	updates, stop := application.eventBus.Subscribe(8)
	defer stop()
	for range 2 {
		application.coordinator.recordSteamPlayed(ctx, steamGames(t, steam))
		application.coordinator.refreshUnwatchedChanges(ctx)
	}
	seen := map[string]int{}
	for len(updates) > 0 {
		event := <-updates
		if event.Type == gameActive {
			seen[event.GameID]++
		}
	}
	if seen["steam-game"] != 1 || seen["manual-game"] != 1 {
		t.Fatalf("each game should be news once: %v", seen)
	}
	game, err := application.database.Game(ctx, "steam-game")
	if err != nil || game.LastPlayed == nil || !game.LastPlayed.Equal(played) {
		t.Fatalf("Steam play time: %v, %v", game.LastPlayed, err)
	}
	game, err = application.database.Game(ctx, "manual-game")
	if err != nil || game.LastChange == nil || !game.LastChange.Equal(written) {
		t.Fatalf("save time of a game with manual backups: %v, %v", game.LastChange, err)
	}
}
