#!/usr/bin/env python3
"""Execute one useHID Agent request, or a sequential JSON-array batch.

One process owns one AgentHID session. State versions and active action IDs must
not be carried into a later invocation.
"""

import json
import sys


def emit(payload, exit_code=0):
    print(json.dumps(payload, ensure_ascii=False))
    return exit_code


def main():
    if len(sys.argv) != 2:
        return emit(
            {
                "success": False,
                "error": "invalid_params",
                "message": "Pass exactly one JSON object or a non-empty JSON array of objects.",
            },
            2,
        )

    try:
        request = json.loads(sys.argv[1])
    except json.JSONDecodeError as error:
        return emit(
            {"success": False, "error": "invalid_json", "message": str(error)}, 2
        )

    is_batch = isinstance(request, list)
    requests = request if is_batch else [request]
    if not requests or any(not isinstance(item, dict) for item in requests):
        return emit(
            {
                "success": False,
                "error": "invalid_params",
                "message": "Expected a JSON object or a non-empty JSON array of objects.",
            },
            2,
        )

    try:
        from usehid import AgentHID
    except ImportError as error:
        return emit(
            {
                "success": False,
                "error": "installation_or_native_backend_unavailable",
                "message": str(error),
                "install": "python -m pip install --upgrade usehid",
            },
            2,
        )

    agent = AgentHID()
    results = []
    for item in requests:
        result = agent.execute(item)
        results.append(result)
        if result.get("success") is not True:
            break

    succeeded = len(results) == len(requests) and all(
        result.get("success") is True for result in results
    )
    if is_batch:
        return emit(
            {"success": succeeded, "completed": len(results), "results": results},
            0 if succeeded else 1,
        )
    return emit(results[0], 0 if succeeded else 1)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        sys.exit(emit({"success": False, "error": "execution_exception", "message": str(error)}, 1))
