<!-- session-control:commit-storage:start -->
## Session Control: commit saved sessions with your code

Session Control saves chat sessions under `.chat/` in this workspace. When you commit code changes, stage and include any related changes under `.chat/` in the same commit as the related code changes, so the saved session history stays with the code it describes.

Unless the user explicitly instructs otherwise for that commit, do not leave changes under `.chat/` unstaged or for a separate commit. This block is managed by Session Control; content outside the markers is not changed by it.
<!-- session-control:commit-storage:end -->
