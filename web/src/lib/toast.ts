import { toast } from 'svelte-sonner';
import { errorMessage } from './api/client.js';

/**
 * Runs `f`, showing its error as a toast (and `success`, if given, when it
 * works). Returns the result, or `undefined` if it failed.
 */
export async function withToast<T>(f: () => Promise<T>, success?: string): Promise<T | undefined> {
	try {
		const result = await f();
		if (success) toast.success(success);
		return result;
	} catch (e) {
		toast.error(errorMessage(e));
		return undefined;
	}
}
