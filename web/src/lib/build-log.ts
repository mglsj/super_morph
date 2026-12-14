import type { BuildStatus } from './api/gen/BuildStatus.js';

/** Starts a log line that begins a step: `::phase::<unix ms> <name>` (server's `PHASE_MARKER`). */
const MARKER = '::phase::';

/** The steps a build goes through, in order (the server's `job.phase` calls). */
export const BUILD_STEPS = ['Set up', 'Get the APK', 'Choose patches', 'Prepare', 'Patch', 'Sign', 'Publish'];

export type StepStatus = 'pending' | 'running' | 'succeeded' | 'failed' | 'cancelled';

export interface LogStep {
	name: string;
	/** Unix ms; null for logs written before steps existed. */
	start: number | null;
	lines: string[];
}

function marker(line: string): { start: number; name: string } | null {
	if (!line.startsWith(MARKER)) return null;
	const rest = line.slice(MARKER.length);
	const space = rest.indexOf(' ');
	const start = Number(rest.slice(0, space));
	if (space < 0 || !Number.isFinite(start)) return null;
	return { start, name: rest.slice(space + 1) };
}

/** Splits a build log into its steps. Lines before the first step (old logs) form a step named "Log". */
export function parseSteps(log: string[]): LogStep[] {
	const steps: LogStep[] = [];
	for (const line of log) {
		const m = marker(line);
		if (m) steps.push({ ...m, lines: [] });
		else if (steps.length) steps[steps.length - 1].lines.push(line);
		else steps.push({ name: 'Log', start: null, lines: [line] });
	}
	return steps;
}

/** The status of step `index` of `count`, from the build's: every step before the last finished. */
export function stepStatus(index: number, count: number, build: BuildStatus): StepStatus {
	if (index < count - 1) return 'succeeded';
	if (build === 'queued') return 'pending';
	return build;
}

/** Seconds step `index` took, or has taken so far; null when unknown. */
export function stepSeconds(steps: LogStep[], index: number, finishedAt: number | null, now: number): number | null {
	const start = steps[index].start;
	if (start === null) return null;
	const end = steps[index + 1]?.start ?? (finishedAt === null ? now : finishedAt * 1000);
	return Math.max(0, (end - start) / 1000);
}

/** Steps a running build hasn't reached yet. */
export function pendingSteps(steps: LogStep[]): string[] {
	const last = steps.at(-1)?.name;
	const reached = last === undefined ? -1 : BUILD_STEPS.indexOf(last);
	return reached < 0 && steps.length ? [] : BUILD_STEPS.slice(reached + 1);
}

/** The log as text to copy: each step a `## name` heading over its lines. */
export function logText(steps: LogStep[]): string {
	return steps
		.map((s) => (s.start === null ? s.lines : [`## ${s.name}`, ...s.lines]).join('\n'))
		.join('\n\n');
}
