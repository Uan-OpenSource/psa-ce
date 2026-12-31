# Contributing to Uan PSA CE

Reports and ideas help the most now. **We cannot take code yet**, not even small fixes.

## Why no code yet

PSA is free under the AGPL, version 3, and a commercial edition is planned as well. For that, whoever sends code has to agree that it can be used in both. The terms for this are not written yet. Until they are, please do not open pull requests: we would have to close them, however good they are.

You are free to change your own copy and to share it under the terms of the [licence](LICENSE).

## Report a problem

First look whether there is an issue about it already. If so, add what is different for you.

Otherwise open a new one and choose **Bug report**. What helps most:

- the version: the commit you built, from `BUILD.txt`
- where PSA runs, and whether you work alone or with a team server
- the exact message, and the steps that lead to it

Use invented data in examples. Remove passwords, join codes and client names, also from screenshots.

**A security problem does not belong in an issue.** See [SECURITY.md](SECURITY.md).

## Suggest something

Open an issue and choose **Feature request**. Say what you want to get done and how you do it now. That is more useful than the design of a button.

You can describe a solution in words. Please do not paste code for us to take over, for the reason above. A few lines that show a problem are fine.

## Look around in the code

- [Building PSA](docs/building.md): how to build it
- [Engineering notes](docs/engineering.md): how it is put together and checked

Set `PSA_SAMPLE_DATA` to an empty folder when you try your own build, so it does not use your real records.

## Why there are few commits here

Uan PSA is developed privately and published here as one commit per public release. Not every
version is released publicly, so version numbers can skip; [the changelog](CHANGELOG.md) lists what
changed in every one.
