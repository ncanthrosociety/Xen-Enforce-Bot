COMMAND.name = "/xeverify"
COMMAND.RequireAdmin = true 

function COMMAND:Execute(gc,msg,VFD,doubt, args) 
	if (msg.reply_to_message==nil) then
		msg:replyLocalizedMessage(gc:getString("language"),"verify/manualVerifyFail")
		return false
	end
	Verify.manualVerify(gc,msg)
end 
