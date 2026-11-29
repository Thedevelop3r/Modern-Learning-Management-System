import { describe, expect, it, vi } from "vitest";
import { openLocalMedia } from "./useSfuSession";

const stream = {} as MediaStream;
const denied = () => Promise.reject(new DOMException("denied", "NotAllowedError"));

describe("openLocalMedia", () => {
  it("asks for camera and microphone together first", async () => {
    const getUserMedia = vi.fn().mockResolvedValue(stream);
    await expect(openLocalMedia(getUserMedia)).resolves.toBe(stream);
    expect(getUserMedia).toHaveBeenCalledTimes(1);
    expect(getUserMedia.mock.calls[0][0]).toMatchObject({ audio: true, video: { width: 1280 } });
  });

  it("falls back to the microphone alone, then the camera alone", async () => {
    const getUserMedia = vi.fn().mockImplementationOnce(denied).mockImplementationOnce(denied).mockResolvedValue(stream);
    await expect(openLocalMedia(getUserMedia)).resolves.toBe(stream);
    expect(getUserMedia.mock.calls.map(([c]) => Object.keys(c).sort().join("+"))).toEqual([
      "audio+video",
      "audio",
      "video",
    ]);
  });

  it("returns null when neither works", async () => {
    await expect(openLocalMedia(vi.fn().mockImplementation(denied))).resolves.toBeNull();
  });
});
