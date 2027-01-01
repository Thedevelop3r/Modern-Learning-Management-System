import { ApiError } from "./http";

export const MAX_AVATAR_BYTES = 2 * 1024 * 1024;

export function userAvatarUrl(origin: string, userId: string, version?: number): string {
  const url = new URL(`/v1/users/${userId}/avatar`, origin);
  if (version !== undefined) {
    url.searchParams.set("v", String(version));
  }
  return url.toString();
}

/**
 * Center-crops and scales an image file to at most `maxDim x maxDim` pixels
 * as JPEG before uploading so profile photos stay crisp and lightweight.
 */
export async function resizeAvatarImage(file: File, maxDim = 256): Promise<Blob> {
  if (file.size > MAX_AVATAR_BYTES * 4) {
    throw new Error("Please choose an image smaller than 8 MB.");
  }
  if (typeof createImageBitmap !== "function" || typeof document === "undefined") {
    if (file.size > MAX_AVATAR_BYTES) {
      throw new Error("Avatar image must be at most 2 MB.");
    }
    return file;
  }
  const bitmap = await createImageBitmap(file);
  try {
    const side = Math.min(bitmap.width, bitmap.height);
    const sx = Math.floor((bitmap.width - side) / 2);
    const sy = Math.floor((bitmap.height - side) / 2);
    const target = Math.min(side, maxDim);

    const canvas = document.createElement("canvas");
    canvas.width = target;
    canvas.height = target;
    const ctx = canvas.getContext("2d");
    if (!ctx) return file;
    ctx.drawImage(bitmap, sx, sy, side, side, 0, 0, target, target);

    const blob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob(resolve, "image/jpeg", 0.85),
    );
    if (!blob) return file;
    if (blob.size > MAX_AVATAR_BYTES) {
      throw new Error("Resized avatar exceeds the 2 MB limit.");
    }
    return blob;
  } finally {
    bitmap.close();
  }
}

export async function uploadMyAvatar(
  origin: string,
  accessToken: string,
  image: Blob,
): Promise<{ avatar_url: string }> {
  const response = await fetch(new URL("/v1/me/avatar", origin), {
    method: "PUT",
    headers: {
      Authorization: `Bearer ${accessToken}`,
      "Content-Type": image.type || "image/jpeg",
    },
    body: image,
    cache: "no-store",
  });
  if (!response.ok) {
    let detail: string | undefined;
    try {
      const problem = (await response.json()) as { detail?: string; title?: string };
      detail = problem.detail ?? problem.title;
    } catch {
      // Ignore non-JSON error bodies.
    }
    throw new ApiError(
      response.status,
      detail,
      detail ?? `Upload failed with status ${response.status}`,
    );
  }
  return (await response.json()) as { avatar_url: string };
}

export async function deleteMyAvatar(origin: string, accessToken: string): Promise<void> {
  const response = await fetch(new URL("/v1/me/avatar", origin), {
    method: "DELETE",
    headers: { Authorization: `Bearer ${accessToken}` },
    cache: "no-store",
  });
  if (!response.ok && response.status !== 204) {
    throw new ApiError(response.status, undefined, `Delete failed with status ${response.status}`);
  }
}
