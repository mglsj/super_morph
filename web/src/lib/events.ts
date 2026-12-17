import type { Event } from './api/gen/Event.js';

/** What `/api/events` sends: the server's events, plus `lagged` when this client fell behind. */
export type ServerEvent = Event | { type: 'lagged' };

type Handler = (e: ServerEvent) => void;

/**
 * Whether an event can change the notifications: the server says so, a build
 * finished (its outcome is recorded with it), or events may have been missed.
 */
export const touchesNotifications = (e: ServerEvent) =>
	e.type === 'notifications' ||
	e.type === 'lagged' ||
	(e.type === 'build' && (e.status === 'succeeded' || e.status === 'failed'));

const handlers = new Set<Handler>();
let source: EventSource | null = null;

/**
 * Calls `handler` for each server event until the returned function is
 * called. One EventSource is shared and closed when nobody listens. After a
 * reconnect, handlers get `lagged`, since events may have been missed.
 */
export function onServerEvent(handler: Handler): () => void {
	handlers.add(handler);
	if (!source) {
		source = new EventSource('/api/events');
		let opened = false;
		source.onopen = () => {
			if (opened) emit({ type: 'lagged' });
			opened = true;
		};
		source.onmessage = (m) => {
			try {
				emit(JSON.parse(m.data) as ServerEvent);
			} catch {
				/* ignore malformed */
			}
		};
	}
	return () => {
		handlers.delete(handler);
		if (handlers.size === 0) {
			source?.close();
			source = null;
		}
	};
}

function emit(e: ServerEvent) {
	for (const h of handlers) h(e);
}
