# Contributing

Issues and pull requests are welcome, from forks too.

1. Read [`AGENTS.md`](AGENTS.md): its commands, rules and privacy section apply to everyone.
2. Write commit messages as [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), e.g. `fix(sync): refuse a removed phone's old pairing code`.
3. Open a pull request against `main`, titled the same way. Keep the body short, in three parts. **Before:** what was wrong or missing. **After:** what changes. **How:** the approach, and how you tested. CI must pass, and maintainers merge.

To add an exercise, see [`library/README.md`](library/README.md).

## Commit with a noreply email

The repo is public, and so is commit metadata:

```bash
git config user.email "ID+USERNAME@users.noreply.github.com"
```

Your address is under GitHub Settings > Emails, where you can also turn on "Block command line pushes that expose my email".

## Also

- Report vulnerabilities privately: [`SECURITY.md`](SECURITY.md).
- Everyone follows the [Code of Conduct](CODE_OF_CONDUCT.md).
- Contributions are licensed under [Apache-2.0](LICENSE).
