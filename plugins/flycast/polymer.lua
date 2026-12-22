local function read(variable)
    local name = os.getenv(variable)
    local file = name and io.open(name, "r")
    if not file then return nil end
    local text = file:read("*l")
    file:close()
    return text
end

local resume = tonumber(os.getenv("POLYMER_RESUME_STATE") or "")
local current
local pending
local frames = 0
local handled = read("POLYMER_STATE_REQUEST")

local function changeDisc()
    if pending then
        if frames >= 60 then
            flycast.emulator.insertGdrom(pending)
            current, pending = pending, nil
        end
        return
    end
    local path = read("POLYMER_DISC_REQUEST")
    if not path or path == "" or path == current then return end
    if current == nil then
        current = path
        return
    end
    pending, frames = path, 0
    flycast.emulator.openGdrom()
end

local ACK_WRITES = 30
local acked
local ackWrites = 0

local function acknowledge()
    ackWrites = ackWrites - 1
    local ack = io.open(os.getenv("POLYMER_STATE_ACK"), "w")
    if not ack then return end
    ack:write(acked)
    ack:close()
end

local function runState()
    local request = read("POLYMER_STATE_REQUEST")
    if request and request ~= handled then
        handled = request
        local operation, index = request:match("^%d+ (%a+) (%d+)$")
        if operation == "save" then flycast.emulator.saveState(tonumber(index)) end
        if operation == "load" then flycast.emulator.loadState(tonumber(index)) end
        acked, ackWrites = request, ACK_WRITES
    end
    if ackWrites > 0 then acknowledge() end
end

flycast_callbacks = {
    overlay = function()
        frames = frames + 1
        if resume and frames >= 30 then
            flycast.emulator.loadState(resume)
            resume = nil
        end
        if frames % 10 == 0 then runState() end
        if pending or frames % 30 == 0 then changeDisc() end
    end,
}
