/**
 * Unified flush coordinator for RiddleNote.
 *
 * Ensures pending editor commits (CodeMirror, Excalidraw, DatabaseGrid),
 * dirty tab saves, and queued CRDT doc updates all flush deterministically on:
 * - `beforeunload`
 * - `pagehide`
 * - `visibilitychange` -> `hidden` (critical on Android/iOS!)
 * - tab close
 * - vault switch / app pause
 */

export type FlushHandler = (reason: string) => void | Promise<void>;

export class FlushCoordinator {
  private readonly handlers = new Set<FlushHandler>();
  private inFlight: Promise<void> | null = null;
  private dirtyAgain = false;

  register(handler: FlushHandler): () => void {
    this.handlers.add(handler);
    return () => {
      this.handlers.delete(handler);
    };
  }

  get size(): number {
    return this.handlers.size;
  }

  async flushAll(reason: string): Promise<void> {
    if (this.inFlight) {
      this.dirtyAgain = true;
      return this.inFlight;
    }
    const run = async () => {
      do {
        this.dirtyAgain = false;
        const snapshot = Array.from(this.handlers);
        await Promise.allSettled(
          snapshot.map(async (fn) => {
            try {
              await fn(reason);
            } catch (err) {
              console.error(`[sync/flush] handler failed during "${reason}":`, err);
            }
          })
        );
      } while (this.dirtyAgain);
    };
    this.inFlight = run().finally(() => {
      this.inFlight = null;
    });
    return this.inFlight;
  }

  /**
   * Attach browser/WebView lifecycle hooks so edits are never lost when mobile
   * OS backgrounds or kills the WebView.
   */
  attachLifecycleListeners(): () => void {
    if (typeof window === "undefined" || typeof document === "undefined") {
      return () => {};
    }
    const onBeforeUnload = () => {
      void this.flushAll("beforeunload");
    };
    const onPageHide = () => {
      void this.flushAll("pagehide");
    };
    const onVisibility = () => {
      if (document.visibilityState === "hidden") {
        void this.flushAll("visibilitychange:hidden");
      }
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    window.addEventListener("pagehide", onPageHide);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("beforeunload", onBeforeUnload);
      window.removeEventListener("pagehide", onPageHide);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }
}

export const syncFlushCoordinator = new FlushCoordinator();
