import type { App } from './api/gen/App.js';

/** The app's icon from its newest build, or null before one has it (the colored initial shows instead). */
export const appIconUrl = (app: Pick<App, 'id' | 'has_icon'>) => (app.has_icon ? `/api/apps/${app.id}/icon` : null);
