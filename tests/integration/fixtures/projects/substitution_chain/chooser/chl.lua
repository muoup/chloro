package("chooser")
dep("../original/chl.lua", "_", "../middle")
dep("../middle", "_", "../selected/chl.lua")

library()
