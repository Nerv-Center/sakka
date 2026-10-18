# Stylelint source archive

`stylelint-e84551ceb60a293edc4532d1c7c4baaf17983542.tgz` is the unmodified
[official source archive](https://codeload.github.com/stylelint/stylelint/tar.gz/e84551ceb60a293edc4532d1c7c4baaf17983542).
Its SHA-512 integrity value is:

```text
sha512-iYB2SPAOcwDDFw/zNsk7/CQu8yr4dlz9a3exhz5j7/eWf64uRWGrN86ffE5GzEehgSD/lR9jyHeHQ+Cw/Au4ng==
```

This development commit replaces the vulnerable `braces` dependency. A direct
GitHub dependency makes pnpm run upstream's `prepare` script, which installs
contributor dependencies outside Sakka's lockfile. Installing the same bytes as
a local archive avoids that preparation step. The shipped JavaScript needs no
compilation; upstream's preparation only configures Git hooks and patches the
development-only `@types/css-tree` declarations.

The archive retains upstream's MIT license. Runtime dependencies are resolved
by `pnpm-lock.yaml` and included in the normal audit. The checksum and CSS lint
behavior are checked by `build/stylelint.test.ts`. Replace the archive with a
published Stylelint release once it removes `braces` and passes those tests;
remove this archive and its checksum test at the same time.
