# uwsm prints its start-up messages to the text console, where they showed
# between login and the desktop. 2 = no output and no warnings there; uwsm
# still logs everything to the journal. greetd sources /etc/profile (and
# with it this file) before starting the session.
export UWSM_SILENT_START=2
