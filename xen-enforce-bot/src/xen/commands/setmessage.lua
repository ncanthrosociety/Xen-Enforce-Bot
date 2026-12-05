COMMAND.name = "/xesetmessage"
COMMAND.RequireAdmin = true 

function COMMAND:Execute(gc,msg,VFD,doubt, args) 
	if (not args[1]) then 
		--msg:replySendMessage(Localization.getStringLocalized(gc:getString("language"), "basic/commands/badArgs")) 
		msg:replyLocalizedMessage(gc:getString("language"),"basic/commands/badArgs")

		return 
	end 
	-- The command may carry an @BotName suffix, so measure it instead of assuming its length.
	local _, commandEnd = string.find(msg.text,"^%s*%S+%s+")
	local result = Verify.setWelcomeMessage(gc,msg,commandEnd)
	-- Only the "rejected" text uses the argument, which is Telegram's reason.
	msg:replyLocalizedMessage(gc:getString("language"),result,Telegram.lastError)
	gc.invalidated = true
end 