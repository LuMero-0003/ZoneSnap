# ZoneSnap

화면을 미리 구역으로 나눠 두고, 창을 끌어다 놓거나 단축키로 그 구역에 딱 맞게 넣는 Windows 트레이 프로그램.

## 실행

- 요구 사항: Windows 11 (Windows 10도 동작하지만 모서리 처리는 적용되지 않음), .NET 11 Desktop Runtime
- 실행 파일: `publish\ZoneSnap.exe`. 첫 실행 때 시작 메뉴에 `ZoneSnap` 바로가기가 만들어진다.
- 실행하면 트레이에 아이콘이 생긴다. 창은 뜨지 않는다.

## 빌드

```powershell
dotnet test
```

```powershell
dotnet publish src/ZoneSnap.App -c Release -o publish
```

앱 아이콘(`src/ZoneSnap.App/Assets/app.ico`)은 `AppIcon.cs`의 그리기 코드에서 만든다. 모양을 바꿨으면 빌드한 뒤 다시 생성한다.

```powershell
publish\ZoneSnap.exe --write-icon src\ZoneSnap.App\Assets\app.ico
```

## 사용법

| 동작 | 방법 |
|---|---|
| 창을 구역에 넣기 | 창을 끄는 동안 `Alt`를 누르고 있으면 구역이 보인다. 구역 위에서 놓는다. |
| 두 구역에 걸쳐 넣기 | `Alt`를 누른 채 구역 경계 근처에서 놓는다. |
| Windows 기본 동작으로 끌기 | `Alt`를 누르지 않는다. |
| 구역에서 꺼내기 | 스냅된 창을 끌면 원래 크기로 돌아온다. |
| 구역 편집 | `Ctrl+Alt+E` 또는 트레이 메뉴 `구역 편집` |
| 레이아웃 빠른 선택 | `Ctrl+Alt+L` |
| 활성 창을 N번 구역으로 | `Ctrl+Alt+1` ~ `Ctrl+Alt+9` |
| 활성 창을 옆 구역으로 | `Win+←/→/↑/↓` |

편집기: 구역을 클릭하면 세로로, `Shift`+클릭하면 가로로 나뉜다. 경계선을 끌어 크기를 바꾸고, 경계선을 우클릭하면 양쪽 구역이 합쳐진다. 구역의 크기 표시를 클릭하면 숫자로 입력할 수 있다.

단축키, 스냅 키, `Win+방향키` 가로채기는 트레이 메뉴 `설정…`에서 바꾼다.

## 파일 위치

- 설정: `%APPDATA%\ZoneSnap\settings.json` (읽지 못하면 `.bad-날짜시간`으로 보존하고 기본값으로 시작)
- 로그: `%APPDATA%\ZoneSnap\zonesnap.log`

## 알려진 한계

- 관리자 권한으로 실행된 창은 옮기지 못한다(로그에 한 줄 남는다).
- 크기 조절이 안 되는 창과 전체 화면 창은 대상이 아니다.
- 창이 구역에 빈틈없이 붙도록 창의 반투명 테두리를 구역 밖으로 몇 픽셀 내보내므로, 이웃 구역의 창과 그만큼 겹친다.
- 스냅된 창은 모서리가 각지게 바뀌고, 구역에서 꺼내거나 ZoneSnap을 정상 종료하면 돌아온다. ZoneSnap이 강제 종료되면 해당 앱을 다시 시작할 때까지 각진 채로 남는다.
- 끌 때 원래 크기로 되돌리는 동작은 일부 프로그램에서 적용되지 않을 수 있다. 그 경우 스냅된 크기 그대로 끌린다.
- `Windows 시작 시 실행`은 등록 당시의 실행 파일 경로를 기억한다. 실행 파일을 옮겼으면 다시 체크한다.
