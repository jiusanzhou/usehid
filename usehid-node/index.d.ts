/** Synchronous Agent v1 JSON client. */
export declare class AgentHID {
  constructor();

  /**
   * Execute one Agent v1 JSON request and return the core JSON response.
   *
   * This blocks Node's event-loop thread until the action completes.
   */
  executeJson(jsonString: string): string;

  /** Release native resources. Idempotent; executeJson after close throws. */
  close(): void;
}
