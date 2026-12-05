COMMAND.name = "/xesetmessage"
COMMAND.RequireAdmin = true 

function COMMAND:Execute(gc,msg,VFD,doubt, args) 
	if (not args[1]) then 
		--msg:replySendMessage(Localization.getStringLocalized(gc:getString("language"), "basic/commands/badArgs")) 
		msg:replyLocalizedMessage(gc:getString("language"),"basic/commands/badArgs")

		return 
	end 
	local txmsg = table.concat(args," ")
	if (not string.find(txmsg,"ACTURL")) then 
		--msg:replySendMessage(Localization.getStringLocalized(gc:getString("language"), "config/messageHelp",args[1])) 
		msg:replyLocalizedMessage(gc:getString("language"),"config/messageHelp",args[1])
		return
	end 
	-- The command may carry an @BotName suffix, so measure it instead of assuming its length.
	local _, commandEnd = string.find(msg.text,"^%s*%S+%s+")
	gc:modify("verifyask",msg,commandEnd)
	--msg:replySendMessage(Localization.getStringLocalized(gc:getString("language"), "config/messageSet",args[1])) 
	msg:replyLocalizedMessage(gc:getString("language"),"config/messageSet",args[1])
	gc.invalidated = true
end 