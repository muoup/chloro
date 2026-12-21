package("chooser")
dep("../original/chl.lua", nil, "../middle")
dep("../middle", nil, "../selected/chl.lua")

library()
