# User guide

Every page of Agent Power Guard, from top to bottom of the sidebar. For an overview, see the [README](README.md).

<sub>Screenshots show sample data.</sub>

## Dashboard

![Dashboard](assets/screenshots/dashboard.png)

- **The big sentence** says what is going on: you are here, a job is running, or the PC is about to sleep. Below it is every reason, each with an **Ignore** button.
- **Mode**
  - **Automatic:** the screen turns off and the PC sleeps when you are away and nothing is running.
  - **Always on:** nothing turns off, for as long as you like or for some hours.
  - **Off:** the settings of your system apply.
- **How long to wait**

  | Profile | Screen off | Sleep |
  |---|---|---|
  | Balanced | 2 minutes | 3 minutes |
  | Work | 5 minutes | 10 minutes |
  | Night | 1 minute | 1 minute |
  | Away | | 30 seconds |

- **Plug or battery** is shown at the top, at the bottom left on every page, and as a small sign on the tray icon. Point at it to read more. If it shows a battery although the charger is in, check the cable and the socket: the charger gives no power.
- **Performance** shows the last 5 minutes. From the dashed line on, it counts as busy. The graphics card is only shown and never keeps the PC awake.

### Worth checking

![Worth checking](assets/screenshots/checkup.png)

If a setting will surprise you, for example sleep after only one minute on battery, the dashboard says so. Click the button to put it right, or the cross if you want it that way. Smaller suggestions wait under **When to sleep**.

### Restart USB

![Restart USB](assets/screenshots/usb.png)

For case lights, a mouse, a headset or a camera that **hangs after sleep**. The devices are unplugged and plugged in again by software, so you do not have to restart the PC.

1. Finish calls, recordings and prints, and close your lighting program.
2. Click **Restart USB** and look at the list. Switch off what should stay connected.
3. Click **Restart**, and allow it when your system asks. Each device goes off and comes back within a few seconds, one after the other.
4. For lights: open your lighting program and click **Apply** once.

- **Drives, phones and battery backups are never touched**, so no file gets damaged.
- **Network adapters** are off in the list, because your internet would drop for a moment.
- Use it only when something hangs. If a device does not come back, unplug it once by hand. For lights inside the case, shut down, switch the power off for half a minute and start again.

### Insights

![Insights](assets/screenshots/insights.png)

Below the live graphs is everything the PC did, for a **day**, **7 days**, **30 days** or a **year**. **Earlier** goes back one step.

- **Worth knowing:** the most useful findings in one sentence each, with a button where you can do something about it.
- **When the PC was on:** with you, working without you, or on for nothing.
- **How busy it was:** processor, memory, graphics card, disk and network.
- **Which programs used the most:** choose processor, memory, read and written, or kept the PC awake. Click a program to see all its numbers and its own chart.
- **Your usual week:** the busy hours of each weekday.

![Which programs used the most](assets/screenshots/programs.png)

Point at a chart to read the exact numbers. Recording starts with version 1.5.0. Only names and numbers are written down, only on your PC, and you can switch it off or delete it at the bottom.

## Music and films

![Still there?](assets/screenshots/still-there.png)

A PC cannot see whether you are still listening. So it asks:

1. After 2 hours of music, or 4 hours of film, without a touch, this window appears.
2. The sound goes down slowly over 2 minutes.
3. Touch the mouse, a key, a controller or the volume, and the sound is back as it was. The time starts again.
4. If nobody reacts, the PC sleeps. Your volume is put back when you return.

A new song does not count as you, because players start the next one by themselves. A paused player stops counting after a minute. Change both times under **What keeps it awake**, or choose **As long as it plays**.

## History

![History](assets/screenshots/history.png)

Everything your PC did, on a timeline. Choose **Hour**, **Day**, **7 days**, **Month** or **Year**, and go back with **Earlier**.

| Colour | Meaning |
|---|---|
| Blue | You were here |
| Orange | Nobody was there, and a job kept the PC awake |
| Pink | Nobody was there and nothing was running |
| Empty frame | Asleep |
| Nothing | The PC or the app was off |

- **An hour or a day** also shows when the screen was off, what kept the PC awake and which programs were busy. Point at a part to read the details. Click it to see why.
- **7 days and a month** have one line per day. Click a day to open it.

![A month](assets/screenshots/history-month.png)

- **Every time you were away, and why:** click a line to see it step by step. When you left, what was running and for how long, why the screen went off, why the PC slept, and what woke it up. Below it is the half hour before the sleep: how busy the processor was and which programs ran.

![Step by step](assets/screenshots/history-steps.png)

**Copy as table** copies what you are looking at, for a spreadsheet or a chat. **Copy as JSON** is for programs.

Names and times are stored only on your PC. The details stay for 31 days, the timeline for up to 400 days. You choose how long at the bottom, and you can delete it there.

## Savings

![Savings](assets/screenshots/savings.png)

Electricity, money and CO₂ from the hours in which the screen was off or the PC slept. Enter your price and your watts, or click **Work out my PC's watts**: it reads the parts of your PC and prepares a question that you can paste into any AI chat.

![The watt calculator](assets/screenshots/watts.png)

Click **Copy Prompt**, paste it into the chat, copy the answer and click **Paste Clipboard**, then **Apply AI Response**. If a part was not found, the app says which one. Add it with **+ Add**, and the prompt follows.

## When to sleep

![When to sleep](assets/screenshots/timing.png)

- **Right now** shows whether the PC is plugged in, which times apply at this moment and why. Suggestions appear below it.
- **Your own times** for the screen, for sleep and for the warning before it.
- **Sleep as soon as an agent is done**, without waiting the full time again.
- **At night** and **on battery:** shorter times when you want them. With an almost empty battery the PC sleeps even while something is running, so that nothing is lost. Not while you are using it.
- **Wake the PC at a set time** for a backup or a nightly build.
- **Try it: 15 seconds** lets you see it work right away, one time. Your own times come back by themselves.
- **Reset to default** puts the whole page back. The small arrow next to a changed value puts back only that one.

## What keeps it awake

![What keeps it awake](assets/screenshots/rules.png)

Each rule can be switched off, and each limit moved: jobs and agents, your own programs, downloads, the processor, disk and network of the whole PC, calls, films and music. **Reset to default** brings all of it back.

## Ignored programs

![Ignored programs](assets/screenshots/ignored.png)

Programs on this list never keep the PC awake, whatever they do. A live wallpaper is a good example.

Below it, the app shows which programs kept the PC awake in the last 14 days. If you like, a model judges them: **Claude Code**, or a free one on your PC through Ollama or LM Studio. It only suggests. You decide.

## Coding tools

![Coding tools](assets/screenshots/tools.png)

Click **Connect** next to a tool, and it reports to the app what it is doing:

| The agent | The PC |
|---|---|
| is working, also with one very long command | stays awake |
| asks you something | sends you a message and stays awake for 15 minutes, or until you answer |
| answered, but a background task is still running | stays awake until that is done |
| planned to go on within the hour | stays awake for it |
| was stopped, reached its limit or was closed | may sleep |

After an update the page can say **New version, connect once more**. One click brings the new reports. More in [Coding tools and agents](docs/agents.md).

## Phone and web

![Phone and web](assets/screenshots/remote.png)

Switch on **Allow other devices** and scan the code with your phone. The page opens already signed in, in the same Wi-Fi. Treat the code like a password.

<img src="assets/screenshots/phone.png" alt="The dashboard on a phone" width="280" />

## Notifications

![Notifications](assets/screenshots/alerts.png)

Messages through **ntfy**, **Telegram**, or a **webhook** for Discord, Slack or your own server: when the PC is about to sleep, when it woke up, when an agent waits for you or is done, and when something has kept the PC awake for hours.

## Self-test

![Self-test](assets/screenshots/selftest.png)

Takes 2 or 5 minutes and really tries it: a quiet PC, a job, the end of the job, a video, and quiet again. Nothing is switched off. A result is only green if it was measured. The report at the end is made for GitHub and contains no personal data.

## App and updates

![App and updates](assets/screenshots/app.png)

Start with the system, dark or light colours, updates, and **Uninstall**, which also puts your system settings back.

- **Start fresh** puts all times and rules back to their default. Your ignored programs, connected tools, notifications and history stay.
- **Copy a report** copies your settings and the last 24 hours, for someone who helps you. It contains the names of programs, but no keys and no addresses. Nothing is sent.
