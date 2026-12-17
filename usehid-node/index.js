'use strict';

const { loadNative } = require('./native-loader');

/**
 * Synchronous Agent v1 JSON client.
 *
 * executeJson runs on Node's event-loop thread and can block it while an action
 * types, animates, or otherwise waits. Use a worker thread when that matters.
 */
class AgentHID {
  #native;

  constructor() {
    const { AgentHID: NativeAgentHID } = loadNative();
    this.#native = new NativeAgentHID();
  }

  executeJson(jsonString) {
    return this.#native.executeJson(jsonString);
  }

  close() {
    this.#native.close();
  }
}

module.exports = { AgentHID };
