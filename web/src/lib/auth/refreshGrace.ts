/**
 * Short-lived memory of refresh-token rotations made by this server.
 *
 * lms-api rotates the refresh token on every `POST /v1/auth/refresh` and
 * treats a second use of the old token as theft: it revokes the whole
 * session. Two legitimate restores can present the same cookie at once —
 * two tabs opened together, or a reload while a restore is in flight — and
 * the loser would sign the user out everywhere. Within a few seconds of a
 * rotation, a repeat of the same old token gets the same result back
 * instead of a second backend call.
 *
 * Process-local: correct for the single `web` process this app runs as
 * today; behind several replicas, a repeat that lands on another replica
 * still reaches the backend.
 */
export type RotationResult<T> = { value: T; at: number };

export const REFRESH_GRACE_MS = 10_000;

export class RefreshGrace<T> {
  private readonly entries = new Map<string, RotationResult<T> | Promise<T>>();

  constructor(
    private readonly graceMs: number = REFRESH_GRACE_MS,
    private readonly now: () => number = Date.now,
  ) {}

  /**
   * Runs `rotate` once per presented token within the grace window;
   * concurrent and repeat callers with the same token share its result.
   * A failed rotation is not remembered.
   */
  async rotate(presented: string, rotate: () => Promise<T>): Promise<T> {
    this.prune();
    const existing = this.entries.get(presented);
    if (existing instanceof Promise) return existing;
    if (existing) return existing.value;

    const pending = rotate();
    this.entries.set(presented, pending);
    try {
      const value = await pending;
      this.entries.set(presented, { value, at: this.now() });
      return value;
    } catch (error) {
      this.entries.delete(presented);
      throw error;
    }
  }

  private prune() {
    const cutoff = this.now() - this.graceMs;
    for (const [key, entry] of this.entries) {
      if (!(entry instanceof Promise) && entry.at < cutoff) this.entries.delete(key);
    }
  }
}
