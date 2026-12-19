-- Backing up before an update is now on unless someone turns it off. The old default was off, so a
-- stored 0 means nobody chose. New rows get their value from the application, not the column default.
UPDATE backup_s3_targets SET backup_before_update = 1 WHERE is_default = 1;
