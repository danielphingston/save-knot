package api

import (
	"errors"
	"log/slog"
	"net/http"
	"os"
	"path/filepath"

	"github.com/saveknot/saveknot/internal/artwork"
	"github.com/saveknot/saveknot/internal/core"
)

// cover serves a game's picture from disk: the user's own upload, or a store
// cover that SaveKnot downloads once and then keeps.
func (s *Server) cover(writer http.ResponseWriter, request *http.Request) {
	game, err := s.reader.Game(request.Context(), request.PathValue("id"))
	if errors.Is(err, core.ErrGameNotFound) {
		writeError(writer, http.StatusNotFound, core.ErrGameNotFound)
		return
	}
	if err != nil {
		writeError(writer, http.StatusInternalServerError, err)
		return
	}
	var path string
	if filename, custom := localArtworkFilename(game.ID, game.Image); custom {
		path = filepath.Join(s.artworkDir, filename)
	} else if path, err = s.covers.Cover(request.Context(), game.Image); err != nil {
		// A missing cover is normal; the UI draws the game's initial instead.
		if !errors.Is(err, artwork.ErrNoCover) {
			slog.Debug("load cover art", "game_id", game.ID, "error", err)
		}
		http.NotFound(writer, request)
		return
	}
	//nolint:gosec // path is an application-owned file under the private artwork directory.
	file, err := os.Open(path)
	if err != nil {
		http.NotFound(writer, request)
		return
	}
	defer func() {
		if closeErr := file.Close(); closeErr != nil {
			slog.Warn("close cover art", "error", closeErr)
		}
	}()
	info, err := file.Stat()
	if err != nil {
		http.NotFound(writer, request)
		return
	}
	writer.Header().Set("Cache-Control", "private, no-cache")
	http.ServeContent(writer, request, "", info.ModTime(), file)
}
