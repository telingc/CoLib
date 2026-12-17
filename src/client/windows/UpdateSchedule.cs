using System;
using System.IO;
using System.Security.Principal;

// The existing per-user login preference remains the master switch. No
// service, credentials, elevation, network arguments, or resident process.
internal static class UpdateSchedule
{
    internal const string Interval = "PT4H";
    internal const string Argument = "--periodic";
    internal static string Status { get { return Path.Combine(Setup.Root, "schedule.txt"); } }

#if !SIMULATION
    // Constructing a definition is side-effect free. Registration happens
    // only in Sync, after checking the existing Startup preference.
    static object Definition(dynamic scheduler, string sid)
    {
        dynamic task = scheduler.NewTask(0);
        task.RegistrationInfo.Description = "CoLib · 每四小时检查本机组件的签名更新。可在 CoLib 更新器中关闭。";
        task.Principal.UserId = sid;
        task.Principal.LogonType = 3; // TASK_LOGON_INTERACTIVE_TOKEN
        task.Principal.RunLevel = 0;
        task.Settings.MultipleInstances = 2; // TASK_INSTANCES_IGNORE_NEW
        task.Settings.DisallowStartIfOnBatteries = false;
        task.Settings.StopIfGoingOnBatteries = false;
        task.Settings.StartWhenAvailable = true;
        task.Settings.WakeToRun = false;
        task.Settings.ExecutionTimeLimit = "PT15M";
        dynamic trigger = task.Triggers.Create(1); // TASK_TRIGGER_TIME
        trigger.StartBoundary = DateTime.Now.AddHours(4).ToString("s",System.Globalization.CultureInfo.InvariantCulture);
        trigger.Repetition.Interval = Interval;
        dynamic action = task.Actions.Create(0);
        action.Path = Setup.ProgramPath;
        action.WorkingDirectory = Setup.Root;
        action.Arguments = Argument;
        return task;
    }
#endif

    internal static bool Sync()
    {
        bool enabled = Setup.Automatic;
        try
        {
#if SIMULATION
            string marker = Path.Combine(Setup.Root, "simulate-periodic.task");
            if (File.Exists(Path.Combine(Setup.Root, "simulate-policy.denied")))
                throw new UnauthorizedAccessException();
            if (enabled) File.WriteAllText(marker, Interval + " " + Argument, Release.Utf8);
            else File.Delete(marker);
#else
            string sid;
            using (var user = WindowsIdentity.GetCurrent()) sid = user.User.Value;
            string name = "CoLib Update " + sid;
            dynamic scheduler = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service",true));
            scheduler.Connect();
            dynamic root = scheduler.GetFolder(@"\");
            if (enabled)
            {
                dynamic task = Definition(scheduler, sid);
                root.RegisterTaskDefinition(name,task,6,sid,null,3,null);
            }
            else
            {
                try { root.DeleteTask(name,0); }
                catch (FileNotFoundException) {}
            }
#endif
            File.WriteAllText(Status, enabled ? "periodic" : "off", Release.Utf8);
            return true;
        }
        catch
        {
            // A group policy may block tasks. The Startup link still works,
            // and an obsolete task cannot check when the link is absent.
            try { File.WriteAllText(Status, enabled ? "login-only" : "off", Release.Utf8); } catch {}
            return false;
        }
    }
}
