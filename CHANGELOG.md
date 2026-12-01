# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Pre-alpha. The Python package and the iOS app are `0.1.0`. Neither is on PyPI or the App Store.

### Added

- Schema 1, store 6 and sync protocol 1.
- A CLI and an MCP server for the local store.
- Sync with the iPhone app over the local network.
- WHOOP import.
- `byobot remote`, for an assistant that connects over the internet.
- The activity library.
- `byobot erase` for one record, and `byobot export` for the logbook.
- Apple Health import from the iPhone app.
- `byobot describe`, and query errors that name the closest tables and columns.
- The daily, exercise_progress and weekly_volume_by_muscle views, and a data guide (`byobot schema guide`).
