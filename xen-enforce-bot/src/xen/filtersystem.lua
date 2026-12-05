--- TEMPORARY FILTER SYSTEM CODE! ALL IS CURRENTLY HAX. 
FilterSys = {} 
FilterSys.Entries = {}


FILTER = {} 
dofile("./xen/filters/attackmode.lua")
FilterSys.Entries[1] = FILTER 

FILTER = {} 
dofile("./xen/filters/kicknohandle.lua")
FilterSys.Entries[2] = FILTER 

FILTER = {} 
dofile("./xen/filters/kicknoicons.lua")
FilterSys.Entries[3] = FILTER 

FILTER = {} 
dofile("./xen/filters/phraseban.lua")
FilterSys.Entries[4] = FILTER 

FILTER = {} 
dofile("./xen/filters/kickearlymedia.lua")
FilterSys.Entries[5] = FILTER 

FILTER = {} 
dofile("./xen/filters/verifymute.lua")
FilterSys.Entries[6] = FILTER 


FILTER = {} 
dofile("./xen/filters/mediadelay.lua")
FilterSys.Entries[7] = FILTER 

FILTER = {} 
dofile("./xen/filters/captcha.lua")
FilterSys.Entries[8] = FILTER 

--gc, msg, VFD, doubt

function FilterSys.NewMember(gc, msg, VFD, doubt,newuser)  
	local reported = false
	for pos,flt in pairs(FilterSys.Entries) do   
		local ok,res = pcall(flt.NewUser,flt,newuser,msg.chat,msg,gc,VFD,doubt,msg.from)
		print(ok,res)
		if (ok==false) then 
			-- Carry on with the remaining filters so the member is still challenged.
			local tag = Helpers.reportError("join filter " .. flt.Name, res)
			if not reported then
				msg:replyLocalizedMessage(gc:getString("language"),"basic/commands/commandError",tag)
				reported = true
			end
		elseif (res==true) then 
			return
		end 
	end 
end 
modhook.Add("NewChatMember","Filter",FilterSys.NewMember)



function FilterSys.OnMessage(gc, msg, VFD, doubt)  
	for pos,flt in pairs(FilterSys.Entries) do   
		local ok,res = pcall(flt.OnChatMessage,flt,msg.from,msg.chat,msg,gc,VFD,doubt)
		if (ok==false) then 
			-- Logged only: replying to every failing message would flood the chat.
			Helpers.reportError("message filter " .. flt.Name, res)
		elseif (res==true) then 
			return
		end 
	end 
end 
modhook.Add("OnTextMessage","Filter",FilterSys.OnMessage)


function FilterSys.OnRawMessage(gc, msg, VFD, doubt)  
	for pos,flt in pairs(FilterSys.Entries) do   
		if flt.OnRawMessage then 
			local ok,res = pcall(flt.OnRawMessage,flt,msg.from,msg.chat,msg,gc,VFD,doubt)
			if (ok==false) then 
				Helpers.reportError("raw message filter " .. flt.Name, res)
			elseif (res==true) then 
				return
			end 
		end
	end 
end 
modhook.Add("OnRawMessage","Filter",FilterSys.OnRawMessage)