/**
 * Spread onto inputs that hold identifiers or search terms (usernames,
 * repo names, versions, aliases), so the browser doesn't "correct" them.
 */
export const identifier = {
	autocapitalize: 'none',
	autocorrect: 'off',
	spellcheck: false
} as const;
