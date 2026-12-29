# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through GitHub: open the Security tab of this repository, then "Report a vulnerability".

Do not open a public issue, pull request or discussion for a vulnerability.

Include the affected component, the steps to reproduce, and the impact you see. A maintainer will acknowledge the report, discuss a fix with you in the private advisory, and publish the advisory once a fix is released.

## Supported versions

Only the latest release and the `main` branch receive security fixes.

## Scope

In scope: the API, the worker, the MCP Kanban server, the console, the egress proxy, the executor image and task pod isolation, and the delegation and authorization flow between them.

Out of scope: vulnerabilities in third-party services we depend on (FerrisKey, Iggy, Ollama, Postgres). Report those to their own projects.
