import { error } from '@sveltejs/kit';

// RFC 2324. The API answers this path with a real 418 too (`ui_fallback`).
export function load() {
	error(418, "HTTP/1.1 418 I'm a teapot");
}
