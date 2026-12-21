#!/usr/bin/env python3
"""A stand-in language server for the smoke tests.

It speaks just enough LSP to prove three things the real servers cannot prove cheaply here:
that a language starts its own server, that the command line from `config.toml` reaches it,
and that the editor answers the requests a server sends back (`workspace/configuration`).

Every step is appended to the log named by `--log=`, one `kind<TAB>text` line each.
"""

import json
import sys


def parse_args(argv):
    tag, log = "?", None
    for a in argv:
        if a.startswith("--tag="):
            tag = a.split("=", 1)[1]
        elif a.startswith("--log="):
            log = a.split("=", 1)[1]
    return tag, log


def main():
    tag, log = parse_args(sys.argv[1:])

    def note(kind, text):
        if not log:
            return
        with open(log, "a", encoding="utf-8") as f:
            f.write(f"{kind}\t{text}\n")

    note("argv", " ".join(sys.argv[1:]))

    out = sys.stdout.buffer
    inp = sys.stdin.buffer

    def send(msg):
        body = json.dumps(msg).encode()
        out.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        out.flush()

    def diag(uri):
        send({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": [{
                    "range": {"start": {"line": 0, "character": 0},
                              "end": {"line": 0, "character": 1}},
                    "severity": 1,
                    "message": f"fakelsp:{tag} {uri.rsplit('/', 1)[-1]}",
                }],
            },
        })

    opened = {"uri": ""}

    while True:
        length = 0
        while True:
            line = inp.readline()
            if not line:
                return
            line = line.strip()
            if not line:
                break
            if line.lower().startswith(b"content-length:"):
                length = int(line.split(b":", 1)[1])
        if not length:
            return
        msg = json.loads(inp.read(length))
        method = msg.get("method")
        mid = msg.get("id")

        if method:
            note("recv", method)

        if method and mid is not None:
            if method == "initialize":
                send({"jsonrpc": "2.0", "id": mid, "result": {"capabilities": {
                    "textDocumentSync": 1,
                    "definitionProvider": True,
                    "hoverProvider": True,
                    "completionProvider": {"triggerCharacters": [], "resolveProvider": True},
                    "referencesProvider": True,
                    "documentSymbolProvider": True,
                    "foldingRangeProvider": True,
                    "selectionRangeProvider": True,
                    "documentFormattingProvider": True,
                    "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
                    "renameProvider": {"prepareProvider": True},
                    "codeActionProvider": {"resolveProvider": True},
                    "workspaceSymbolProvider": True,
                }}})
            elif method == "textDocument/definition":
                uri = msg["params"]["textDocument"]["uri"]
                send({"jsonrpc": "2.0", "id": mid, "result": [{
                    "uri": uri,
                    "range": {"start": {"line": 0, "character": 0},
                              "end": {"line": 0, "character": 1}},
                }]})
            elif method == "textDocument/hover":
                send({"jsonrpc": "2.0", "id": mid, "result": {
                    "contents": {"kind": "plaintext", "value": f"fakelsp-hover:{tag}"}}})
            elif method == "textDocument/completion":
                send({"jsonrpc": "2.0", "id": mid, "result": {
                    "items": [{"label": f"fakelsp_item_{tag}"}]}})
            elif method == "completionItem/resolve":
                label = msg["params"].get("label", "")
                send({"jsonrpc": "2.0", "id": mid, "result": {
                    "label": label, "detail": "resolved detail", "documentation": "resolved docs"}})
            elif method == "textDocument/references":
                uri = msg["params"]["textDocument"]["uri"]
                send({"jsonrpc": "2.0", "id": mid, "result": [
                    {"uri": uri, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}}},
                    {"uri": uri, "range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 2}}},
                ]})
            elif method == "textDocument/documentSymbol":
                send({"jsonrpc": "2.0", "id": mid, "result": [{
                    "name": "main", "kind": 12,
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 9}},
                    "selectionRange": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 7}},
                }]})
            elif method == "textDocument/foldingRange":
                send({"jsonrpc": "2.0", "id": mid, "result": [{"startLine": 1, "endLine": 3, "kind": "region"}]})
            elif method == "textDocument/selectionRange":
                send({"jsonrpc": "2.0", "id": mid, "result": [{
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}},
                    "parent": {
                        "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 9}},
                        "parent": {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 26}}},
                    },
                }]})
            elif method == "textDocument/formatting":
                send({"jsonrpc": "2.0", "id": mid, "result": [{
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 999, "character": 0}},
                    "newText": "fn main() { let rune = 1; } // formatted\n",
                }]})
            elif method == "textDocument/signatureHelp":
                send({"jsonrpc": "2.0", "id": mid, "result": {
                    "signatures": [{
                        "label": "fn main() -> ()",
                        "documentation": "program entry",
                        "parameters": [{"label": "()"}],
                    }],
                    "activeSignature": 0, "activeParameter": 0}})
            elif method == "textDocument/prepareRename":
                send({"jsonrpc": "2.0", "id": mid, "result": {
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}},
                    "placeholder": ""}})
            elif method == "textDocument/rename":
                uri = msg["params"]["textDocument"]["uri"]
                new_name = msg["params"].get("newName", "")
                send({"jsonrpc": "2.0", "id": mid, "result": {"changes": {uri: [{
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}},
                    "newText": new_name,
                }]}}})
            elif method == "textDocument/codeAction":
                uri = msg["params"]["textDocument"]["uri"]
                send({"jsonrpc": "2.0", "id": mid, "result": [{
                    "title": "Make fn public", "kind": "quickfix", "isPreferred": True,
                    "edit": {"changes": {uri: [{
                        "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}},
                        "newText": "pub fn",
                    }]}},
                }]})
            elif method == "workspace/symbol":
                send({"jsonrpc": "2.0", "id": mid, "result": [{
                    "name": "main", "kind": 12, "containerName": "crate",
                    "location": {"uri": opened["uri"], "range": {
                        "start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 4}}},
                }]})
            else:
                send({"jsonrpc": "2.0", "id": mid, "result": None})
            continue

        if method == "initialized":
            # Ask the client something only a real server asks, and log what comes back.
            note("sent", "workspace/configuration")
            send({"jsonrpc": "2.0", "id": 900, "method": "workspace/configuration",
                  "params": {"items": [{"section": "editor-lite"}]}})
        elif method == "textDocument/didOpen":
            opened["uri"] = msg["params"]["textDocument"]["uri"]
            td = msg["params"]["textDocument"]
            note("didOpen", f"{td.get('languageId', '?')} {td.get('uri', '')}")
            diag(opened["uri"])
        elif method == "textDocument/didChange":
            diag(msg["params"]["textDocument"]["uri"])
        elif method == "exit":
            return
        elif mid == 900:
            note("config-reply", json.dumps(msg.get("result")))


if __name__ == "__main__":
    main()
