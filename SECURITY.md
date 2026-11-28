# Security

metadata reads untrusted files (images, PDFs, Office documents, audio and video) and removes
data from them, so parser bugs and cleaning gaps matter.

## Reporting a problem

Please do not open a public issue for a vulnerability. Report it privately through GitHub's
*Security > Report a vulnerability* on this repository, with a file that reproduces it if you can
(remove anything sensitive first). You can expect an acknowledgement within a week.

## What counts

- A crash, hang or runaway memory use on a crafted file.
- A file that is reported as clean but still carries metadata the app claims to remove.
- A report that verifies although it was altered, or a way to forge a signature.
- The app or installer modifying files, the registry or the system beyond what its documentation says.

## Out of scope

- AI detection reads what a file declares about itself; an unlabeled generated file is not detected.
- C2PA manifests are reported as present, not validated.
- Report signatures prove a report was not changed after signing by the key it names, not who owns the key.
