# Security Policy

TidyAI works directly with files on people's computers, so we take security seriously.

## Reporting a vulnerability

**Please do not open a public issue.** Report it privately through
[GitHub's private vulnerability reporting](https://github.com/umair13adil/tidyai/security/advisories/new).

Include what you found, steps to reproduce it, and the impact you expect. We aim to reply within 7 days.

## What counts as a security issue

- Any way to make TidyAI touch files outside the folders a user allowed
- Any way to make TidyAI delete files permanently or skip the undo journal
- Prompt injection (for example, a file name or file content) that causes actions the user did not approve
- Any network access other than the local model server and the model download

## Supported versions

Only the latest release receives security fixes while TidyAI is in early development.
