# TidyAI privacy policy

Last updated: 25 December 2026. This is the same policy as [the web page](https://www.seednseeds.com/tidyai/privacy/) that the app and the Microsoft Store link to.

TidyAI is a desktop app by Umair Adil that organizes files on your computer. It has no account, no ads and no telemetry of its own. **TidyAI does not collect, sell or share your personal information.**

## What TidyAI reads

TidyAI looks inside folders you choose. It reads file names, sizes, dates and types to show what is in a folder and to suggest changes. It reads what is inside files only for these tasks:

- **Renaming documents by content.** It reads the text at the start of PDFs and scans. The text is not kept, but the new names are based on it.
- **Finding identical copies.** It compares the contents of files, for duplicates and folder reports. The contents are not kept.
- **Working with pictures.** In Images, it opens the pictures in the folder you choose to show them, find blurry or similar ones and make the edited copies you ask for. It also reads the details saved in a photo, such as the date, the camera and whether there is a location. When you use an AI tool there, the AI model on your computer looks at the pictures and describes what they show, including any text in them. It does not recognize who people are.
- **Offering memories.** When you open a folder in Images, TidyAI checks some of the photos for faces, to know whether to offer collages and videos. When you ask it to find moments, it checks all of them, with their dates. This happens on your computer, with a small model that comes with the app. It finds where a face is in a photo, so that a collage doesn't cut it off. It does not recognize whose face it is, compare faces or group photos by person. You can turn this off in Images.
- **Working with videos.** In Videos, it opens the videos in the folder you choose to show stills, work out what kind of videos they are and make the copies you ask for. It also reads the details saved in a video, such as the date, the camera and whether there is a location. When you use an AI tool there, the AI model on your computer looks at a few stills from each video and describes what they show. The sound is not analyzed.
- **Recognizing films.** It compares the names of film files with a list of films that comes with TidyAI, to find their year and genre. This happens on your computer, and film names are not sent anywhere.

To show which files you opened lately, it reads the list of recently opened files that your system keeps. It uses only the entries for the folder you chose, and keeps no copy of the list.

To find AI models you already have, it looks in the model folders of other AI apps, such as Ollama and LM Studio. If there is no model there, or when you ask it to search, it also looks through the folder and file names in your user folder and on your PC's built-in drives. It opens only the AI model files it finds and the small files where Ollama and LM Studio note their models, and keeps no list of the rest. All of this happens on your computer.

## The AI model

An AI model that runs on your computer reads your typed requests and suggests what to do with a folder. Pictures and stills from videos are looked at by a model on your computer too. Your requests, file names, pictures, videos and files are not sent to an online AI service. The model can be wrong, so TidyAI shows a preview before it changes anything.

## What TidyAI stores

These stay on your computer, in TidyAI's own data folders:

- your settings, the folders you added and how you like files to be named
- the tasks you repeat and your latest requests, which you can clear or turn off in Settings
- the AI models you downloaded
- for folders you added that are large or slow to read: the names, folders, sizes and dates of the files in them, so the folder opens faster the next time. Rescan replaces this, and removing the folder from TidyAI in Settings deletes it
- the AI model's latest suggestions for each folder, and for videos what the file says about itself, such as its length, date and camera, and whether there is a location. Both are deleted with the folder too
- a short description of each picture the AI model has looked at, with a suggested name, a group and a few search words, so it doesn't have to look again. The picture itself, its name and its folder are not stored with it. You can remove these descriptions in Images
- for photos checked for faces: where the faces are, the size and sharpness of the photo, and a small code to find near copies. No picture of a face and nothing that identifies a person is stored. The same button in Images removes this
- the moments TidyAI found: the paths and dates of their photos, a title, the choices you made and which files you made from them, so you can open them again under Memories. No copy of a photo is stored. You can remove each one there
- the same kind of description for each video the AI model has looked at. You can remove these in Videos
- a history of requests and changes, including file names and folder paths, so you can undo them. If you save descriptions or text from pictures or videos to a file, the history includes that text
- technical logs of the AI model

You can clear history, or choose how long it is kept, in Settings. If you installed TidyAI from the Microsoft Store, uninstalling it removes its app data. Your own files are never removed.

Edited pictures are saved as new files in a “TidyAI copies” folder inside the folder you chose, and the originals stay as they are. An edited copy can still hold the photo's hidden details, such as its location, unless you use “Remove private details”.

Collages and videos you make in Memories are saved there too, without the hidden details of the photos. They show the title and dates you leave turned on. The tunes that come with TidyAI are part of the app. Music of your own is read only to put it in the video. TidyAI doesn't send them to anyone. If you press Share, your system passes the file to the app you choose.

Edited videos go to the same folder. Smaller, converted and silent copies are made without the location, date and camera of the original.

## Folder reports

A folder report is saved only where you choose, and TidyAI never sends it anywhere. File and folder names are left out unless you turn them on. Who sees a saved report is up to you.

## When TidyAI goes online

TidyAI goes online only to download an AI model, after you ask for it. The AI tools for pictures and videos need a model of their own. The files come from [Hugging Face](https://huggingface.co/privacy), which receives your IP address and the name of the model, as any website you download from does.

Links in the app, such as "Report a problem", open in your browser. A report is a public GitHub issue that you write and send yourself. [GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-privacy-statement) covers it.

## What Microsoft may collect on Windows

TidyAI shows its window with Microsoft Edge WebView2, a part of Windows. WebView2 may send Microsoft diagnostic and crash data about how it runs. You can limit this under Diagnostic data in Windows settings. If you install TidyAI from the Microsoft Store, Microsoft may also collect install and crash data. [Microsoft's privacy statement](https://privacy.microsoft.com/privacystatement) covers both.

## Children

TidyAI is not aimed at children and collects no information from anyone.

## Changes and questions

Changes to this policy are published on this page, with a new date. For questions, [open an issue on GitHub](https://github.com/umair13adil/tidyai/issues). Issues are public, so leave out private details.
