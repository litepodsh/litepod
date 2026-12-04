// The API speaks WebAuthn JSON (binary fields as base64url); the browser API
// wants ArrayBuffers. These convert at the edge, in both directions.

type Json = Record<string, unknown>;

export function toBase64Url(buffer: ArrayBuffer): string {
	let binary = '';
	for (const byte of new Uint8Array(buffer)) binary += String.fromCharCode(byte);
	return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function fromBase64Url(value: string): ArrayBuffer {
	const base64 = value.replace(/-/g, '+').replace(/_/g, '/');
	const binary = atob(base64 + '='.repeat((4 - (base64.length % 4)) % 4));
	return Uint8Array.from(binary, (char) => char.charCodeAt(0)).buffer;
}

/** Whether this browser can use a passkey on this page at all. */
export function passkeysSupported(): boolean {
	return typeof window !== 'undefined' && window.isSecureContext && 'PublicKeyCredential' in window;
}

function withIds(list: unknown): PublicKeyCredentialDescriptor[] | undefined {
	return (list as { id: string; type: 'public-key' }[] | undefined)?.map((cred) => ({
		...cred,
		id: fromBase64Url(cred.id),
	}));
}

/** Runs `navigator.credentials.create` with the API's options; returns the JSON to send back. */
export async function createPasskey(options: { publicKey: Json }): Promise<Json> {
	const pk = options.publicKey;
	const user = pk.user as Json;
	const credential = (await navigator.credentials.create({
		publicKey: {
			...pk,
			challenge: fromBase64Url(pk.challenge as string),
			user: { ...user, id: fromBase64Url(user.id as string) },
			excludeCredentials: withIds(pk.excludeCredentials),
		} as unknown as PublicKeyCredentialCreationOptions,
	})) as PublicKeyCredential;
	const response = credential.response as AuthenticatorAttestationResponse;
	return {
		id: credential.id,
		rawId: toBase64Url(credential.rawId),
		type: credential.type,
		response: {
			attestationObject: toBase64Url(response.attestationObject),
			clientDataJSON: toBase64Url(response.clientDataJSON),
			transports: response.getTransports?.() ?? [],
		},
		extensions: {},
	};
}

/** Runs `navigator.credentials.get` with the API's options; returns the JSON to send back. */
export async function getPasskey(options: { publicKey: Json }): Promise<Json> {
	const pk = options.publicKey;
	const credential = (await navigator.credentials.get({
		publicKey: {
			...pk,
			challenge: fromBase64Url(pk.challenge as string),
			allowCredentials: withIds(pk.allowCredentials),
		} as unknown as PublicKeyCredentialRequestOptions,
	})) as PublicKeyCredential;
	const response = credential.response as AuthenticatorAssertionResponse;
	return {
		id: credential.id,
		rawId: toBase64Url(credential.rawId),
		type: credential.type,
		response: {
			authenticatorData: toBase64Url(response.authenticatorData),
			clientDataJSON: toBase64Url(response.clientDataJSON),
			signature: toBase64Url(response.signature),
			userHandle: response.userHandle ? toBase64Url(response.userHandle) : null,
		},
		extensions: {},
	};
}
