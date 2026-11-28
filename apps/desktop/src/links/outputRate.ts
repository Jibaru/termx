/**
 * How fast a terminal receives output, to leave links alone while a
 * program floods it: looking for paths in text that scrolls away at once
 * is work for nothing, and costs the frames the terminal needs.
 *
 * Two buckets of `windowMs` each: the output is streaming while the bytes
 * of the current and the previous bucket pass `thresholdBytes`, and for
 * `quietMs` after the last output of a flood.
 */
export class OutputRate {
  private bucketStart = 0;
  private current = 0;
  private previous = 0;
  private floodUntil = 0;
  lastOutputAt = Number.NEGATIVE_INFINITY;

  constructor(
    private readonly thresholdBytes = 64 * 1024,
    private readonly windowMs = 500,
    private readonly quietMs = 300,
    private readonly now: () => number = () => performance.now(),
  ) {}

  record(bytes: number): void {
    const now = this.now();
    this.roll(now);
    this.current += bytes;
    this.lastOutputAt = now;
    if (this.current + this.previous >= this.thresholdBytes) this.floodUntil = now + this.quietMs;
  }

  /** Whether output is streaming fast now. */
  get streaming(): boolean {
    const now = this.now();
    this.roll(now);
    return now < this.floodUntil || this.current + this.previous >= this.thresholdBytes;
  }

  private roll(now: number): void {
    const elapsed = now - this.bucketStart;
    if (elapsed < this.windowMs) return;
    this.previous = elapsed < 2 * this.windowMs ? this.current : 0;
    this.current = 0;
    this.bucketStart = now - (elapsed % this.windowMs);
  }
}
