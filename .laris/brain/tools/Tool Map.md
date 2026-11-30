---
type: map
domain: tools
level: 2
summary: 'Pick the smallest tool that does the job: status, search, read, extract, write only after approval.'
version: 1.2.0
parent: '[[Tools and Workflows]]'
---

# Tool Map

Pick the smallest tool that does the job: status, search, read, extract, write only after approval.


Client tools run on the user's machine (after Claude's client tools): str_replace_based_edit_tool views a file or folder and, after approval, creates or edits one; bash runs a command after approval; memory keeps notes in /memories across sessions. glob and grep find files and lines without a shell. Server tools run on the server for every client (after Claude's server tools): web_search finds pages through the deployment's search API, web_fetch reads one public page as an honest, well-known program (robots.txt is followed; a refusal is final), paper_search finds scholarly works, code_execution runs Python or a shell in a sandbox without network, advisor gives a plan or a correction from the whole conversation, and the browser_* tools drive a real browser on the server (a terminal with its own browser uses that one). search_corpus finds passages of the project's corpus and ingest_document adds a file to it. Brain tools navigate internal guidance and never serve as evidence.
