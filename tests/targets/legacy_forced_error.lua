-- Test-only command, mounted into the bot by tests/compose.yaml.
COMMAND.name = "/xetesterror"
COMMAND.RequireAdmin = true

function COMMAND:Execute()
	error("forced test error")
end
