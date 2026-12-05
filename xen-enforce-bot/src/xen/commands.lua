Commands = {}
Commands.CommandTable = {}


local a = file.Find("./xen/commands/","*.lua")
for k,v in pairs(a) do
	COMMAND = {} 
	print("Loaded command" .. v)
	dofile(v)
	Commands.CommandTable[COMMAND.name] = COMMAND;
end 


local function OnMessage(gc,msg, VFD, doubt)
	local mtext = string.explode(msg.text) -- splits on any whitespace, including new lines
	local lc 

	if mtext~=nil and mtext[1]~=nil then 
		mtext[1] = Helpers.quickFormat(mtext[1], "@" .. root.botUsername, "") -- strips bot username from bot commands
		--print(mtext[1])
		local cmdLookup = Commands.CommandTable[mtext[1]]
		table.remove(mtext,1)
		if (cmdLookup~=nil) then 
			if cmdLookup.RequireAdmin then 
				if (msg:isSenderAdmin()) then 
					local s,e = pcall(function()  
							cmdLookup:Execute(gc,msg,VFD,doubt,mtext)
					end)
					if s==false then 
						local tag = Helpers.reportError("command " .. cmdLookup.name, e)
						msg:replyLocalizedMessage(gc:getString("language"),"basic/commands/commandError",tag)
					end

				else 
					--msg:replySendMessage(Localization.getStringLocalized(gc:getString("language"), "basic/commands/noPermission"))
					msg:replyLocalizedMessage(gc:getString("language"),"basic/commands/noPermission")
				end
			end 
		end 
	end 
end 
modhook.Add("OnTextMessage","commands",OnMessage)
modhook.Add("OnAnonymousAdminMessage","commands",OnMessage)