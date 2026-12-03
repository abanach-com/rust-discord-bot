\set ON_ERROR_STOP on
\set AUTOCOMMIT on

-- Run in the target database after stopping the ETL launcher.
SELECT current_database() AS cutover_database \gset
SELECT set_config('rustybot.cutover_importer', :'import_role', false);

DO $cutover$
DECLARE
    importer pg_roles%ROWTYPE;
BEGIN
    SELECT * INTO STRICT importer
    FROM pg_roles
    WHERE rolname = current_setting('rustybot.cutover_importer');

    IF importer.rolname IN (current_user, session_user)
       OR importer.rolsuper OR importer.rolcreaterole OR importer.rolcreatedb
       OR importer.rolreplication OR importer.rolbypassrls THEN
        RAISE EXCEPTION 'The cutover requires a dedicated, unprivileged import role';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_auth_members
        WHERE member = importer.oid OR roleid = importer.oid
    ) OR EXISTS (
        SELECT 1 FROM pg_shdepend
        WHERE refclassid = 'pg_authid'::regclass
          AND refobjid = importer.oid AND deptype = 'o'
    ) THEN
        RAISE EXCEPTION 'The import role must have no memberships, members or owned objects';
    END IF;
END
$cutover$;

-- Commit the login change before terminating existing sessions.
BEGIN;
ALTER ROLE :"import_role" NOLOGIN;
COMMIT;

DO $cutover$
DECLARE
    backend_pid integer;
BEGIN
    FOR backend_pid IN
        SELECT pid FROM pg_stat_activity
        WHERE usename = current_setting('rustybot.cutover_importer')
    LOOP
        IF NOT pg_terminate_backend(backend_pid, 10000) THEN
            RAISE EXCEPTION 'An importer session did not terminate';
        END IF;
    END LOOP;

    IF EXISTS (
        SELECT 1 FROM pg_prepared_xacts
        WHERE owner = current_setting('rustybot.cutover_importer')
    ) THEN
        RAISE EXCEPTION 'A prepared importer transaction must be resolved before cutover';
    END IF;
END
$cutover$;

BEGIN;
REVOKE ALL PRIVILEGES ON DATABASE :"cutover_database" FROM :"import_role";
REVOKE ALL PRIVILEGES ON ALL TABLES IN SCHEMA public FROM :"import_role";
REVOKE ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public FROM :"import_role";
REVOKE ALL PRIVILEGES ON SCHEMA public FROM :"import_role";

DO $cutover$
DECLARE
    importer_name name := current_setting('rustybot.cutover_importer');
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_roles WHERE rolname = importer_name AND rolcanlogin
    ) OR EXISTS (
        SELECT 1 FROM pg_stat_activity WHERE usename = importer_name
    ) OR EXISTS (
        SELECT 1 FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
          AND (
              has_table_privilege(importer_name, c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE')
              OR has_any_column_privilege(importer_name, c.oid, 'INSERT,UPDATE')
          )
    ) THEN
        RAISE EXCEPTION 'The import role can still log in, has a session or holds write privileges';
    END IF;
END
$cutover$;
COMMIT;
