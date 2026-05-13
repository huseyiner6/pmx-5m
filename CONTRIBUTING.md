# Contributing

PMX-5M is built sprint-by-sprint under [sprints.md](/Users/huseyineryilmaz/Desktop/pmx-5m/sprints.md).

Rules for this repository:

- Do not implement future sprint behavior ahead of the active sprint.
- Do not weaken invariants from [pdr.md](/Users/huseyineryilmaz/Desktop/pmx-5m/pdr.md).
- Use Conventional Commit messages: `feat:`, `fix:`, `test:`, `docs:`, `chore:`, `ci:`, `refactor:`.
- Do not commit secrets, private keys, API credentials, wallet dumps, or local database files.
- Do not add `unwrap` or `expect` to production Rust code.
- Keep command output and sprint evidence under `artifacts/sprint_N/`.

Before committing:

```bash
make verify
```
