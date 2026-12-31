# ApnaDesk privacy

ApnaDesk has no accounts, no adverts and no usage tracking.

**What the ApnaDesk server stores:** your ApnaDesk ID, your app's public key, a device identifier, and the IP address of your last registration. It needs these to connect two PCs by ID.

**Remote sessions:** screen, sound, chat, files and input are encrypted between the two PCs. They go directly where possible. Otherwise they pass through our relay, which cannot read them and does not store them.

**Live Class:** screen, camera and voice pass through our class server so that it can send them to the class. They are encrypted on the way to and from the server. The server does not record or store them. The host sees each student's name and ApnaDesk ID. Students see names only, and only the host sees student cameras.

If the class window has a problem, it sends a short error text with your ApnaDesk ID to the class server's log, so that it can be fixed. That log is limited in size and old lines are deleted.

**On your PC:** settings, log files and recordings stay on your PC. A recording starts only when someone presses Record. It contains the screen and both voices. The person you allow to see your screen can record it, and ApnaDesk then shows you a notice. If you record, tell the other person. Uninstall ApnaDesk to stop using the service.

Questions: open an issue in this repository.
