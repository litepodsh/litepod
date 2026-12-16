# Backup before updating Litepod

**System → System info → Core update → Back up before updating.** When on, applying a Litepod update
first saves an instance backup to the default S3 storage, then installs.

- The backup starts the moment you press **Update**. If another backup or restore is
  running, the update is refused right away and nothing changes.
- The update only continues when the backup finished successfully. If it fails (or takes longer
  than 30 minutes) the update is **cancelled**, nothing is installed, and the reason shows in the
  update status note (`update cancelled: backup before update failed: ...`).
- The backup is recorded in the backup history like a manual one.
- The panel shows "Backing up before updating" while it runs. The container is replaced only after
  the backup ends.
- On by default. Turn the switch off to install without a backup. The choice is stored with the
  default storage target, so saving the storage form keeps it.
- Without S3 storage there is nowhere to save the backup: the switch is disabled and updates
  install without one.
