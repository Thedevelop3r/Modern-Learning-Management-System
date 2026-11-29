import { describe, expect, it, vi } from "vitest";
import { RefreshGrace } from "./refreshGrace";

describe("RefreshGrace", () => {
  it("rotates once for concurrent requests with the same token", async () => {
    const grace = new RefreshGrace<string>();
    let release: (value: string) => void = () => {};
    const rotate = vi.fn(() => new Promise<string>((resolve) => (release = resolve)));

    const first = grace.rotate("old", rotate);
    const second = grace.rotate("old", rotate);
    release("new");

    await expect(first).resolves.toBe("new");
    await expect(second).resolves.toBe("new");
    expect(rotate).toHaveBeenCalledTimes(1);
  });

  it("repeats the result within the window, then forgets it", async () => {
    let now = 1_000;
    const grace = new RefreshGrace<string>(10_000, () => now);
    const rotate = vi.fn().mockResolvedValueOnce("new-1").mockResolvedValueOnce("new-2");

    await expect(grace.rotate("old", rotate)).resolves.toBe("new-1");
    now += 9_000;
    await expect(grace.rotate("old", rotate)).resolves.toBe("new-1");
    now += 2_000;
    await expect(grace.rotate("old", rotate)).resolves.toBe("new-2");
    expect(rotate).toHaveBeenCalledTimes(2);
  });

  it("does not remember a failed rotation", async () => {
    const grace = new RefreshGrace<string>();
    const rotate = vi.fn().mockRejectedValueOnce(new Error("401")).mockResolvedValueOnce("new");

    await expect(grace.rotate("old", rotate)).rejects.toThrow("401");
    await expect(grace.rotate("old", rotate)).resolves.toBe("new");
  });

  it("keeps different tokens apart", async () => {
    const grace = new RefreshGrace<string>();
    const rotate = vi.fn().mockResolvedValueOnce("a").mockResolvedValueOnce("b");

    await expect(grace.rotate("one", rotate)).resolves.toBe("a");
    await expect(grace.rotate("two", rotate)).resolves.toBe("b");
  });
});
