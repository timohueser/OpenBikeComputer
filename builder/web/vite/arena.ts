// The files of the Arena page (`src/pages/Arena.svelte`), which only the dev server has: `pairs.json` holds the pairs of
// routes to compare, and `votes.jsonl` one vote in each line. Both lie in the folder that `OBC_ARENA` names.

import { appendFile, readFile } from "node:fs/promises";
import type { IncomingMessage, ServerResponse } from "node:http";
import { homedir } from "node:os";
import path from "node:path";
import type { Plugin } from "vite";

const MAX_VOTE_BYTES = 8192;

/** The text of a file, or undefined when it does not exist. */
const text = (file: string) => readFile(file, "utf8").catch((error: NodeJS.ErrnoException) => {
    if (error.code === "ENOENT") return undefined;
    throw error;
});

async function answer(folder: string, request: IncomingMessage, response: ServerResponse): Promise<void> {
    const votes = path.join(folder, "votes.jsonl"), call = `${request.method} ${request.url}`;
    const send = (status: number, body: string) => {
        response.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" }).end(body);
    };
    if (call === "GET /pairs.json") {
        const pairs = await text(path.join(folder, "pairs.json"));
        return send(pairs === undefined ? 404 : 200, pairs ?? "{}");
    }
    if (call === "GET /votes.json") return send(200, `[${(await text(votes) ?? "").split("\n").filter(Boolean).join()}]`);
    if (call !== "POST /votes") return send(404, "{}");
    const { host, origin, "content-type": type } = request.headers;
    if (!origin || new URL(origin).host !== host || type !== "application/json") return send(403, "{}");
    let body = "";
    for await (const chunk of request.setEncoding("utf8")) {
        body += chunk;
        if (Buffer.byteLength(body) > MAX_VOTE_BYTES) return send(413, "{}");
    }
    await appendFile(votes, `${JSON.stringify({ ...JSON.parse(body), at: new Date().toISOString() })}\n`);
    send(200, "{}");
}

export function arena(): Plugin {
    const folder = process.env.OBC_ARENA || path.join(homedir(), "obc-route-arena");
    return {
        name: "arena",
        apply: "serve",
        configureServer(server) {
            server.middlewares.use("/arena", (request, response, next) => { answer(folder, request, response).catch(next); });
        },
    };
}
