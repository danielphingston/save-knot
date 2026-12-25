package remote

import (
	"errors"
	"fmt"
	"net/http"
)

// ErrUnavailable marks failures that would repeat for every object, such as a
// lost connection, a rejected token, throttling, or an R2 outage. Callers stop
// a batch on it instead of sending the same doomed request for each item.
var ErrUnavailable = errors.New("R2 is unavailable")

func serviceError(operation string, err error) error {
	if affectsWholeService(err) {
		return fmt.Errorf("%s: %w", operation, errors.Join(err, ErrUnavailable))
	}
	return fmt.Errorf("%s: %w", operation, err)
}

func affectsWholeService(err error) bool {
	var response interface{ HTTPStatusCode() int }
	if !errors.As(err, &response) {
		// No HTTP response means the request never completed.
		return true
	}
	switch status := response.HTTPStatusCode(); status {
	case http.StatusUnauthorized, http.StatusForbidden, http.StatusTooManyRequests:
		return true
	default:
		return status == 0 || status >= http.StatusInternalServerError
	}
}
